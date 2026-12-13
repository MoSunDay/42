/**
 * Map state cloning, undo stack, grid statistics, and brush/fill/prop/marker/path tools.
 */

import { state, $, toast, api } from "../state.js";
import { getTerrainInfo, getMapGeom, screenToGrid, drawMapCanvas } from "./canvas.js";

export function cloneMapObj(m) {
  return JSON.parse(JSON.stringify(m));
}

export function pushMapUndo() {
  if (!state.mapActive) return;
  state.mapUndo.push(cloneMapObj(state.mapActive));
  if (state.mapUndo.length > 40) state.mapUndo.shift();
  state.mapRedo = [];
}

export function computeLocalMapStats(m) {
  let walk = 0;
  const total = m.width * m.height;
  for (let y = 0; y < m.height; y++) {
    for (let x = 0; x < m.width; x++) {
      if (m.walkable[y]?.[x]) walk++;
    }
  }
  const blocked = total - walk;
  const pct = total ? ((walk / total) * 100).toFixed(1) : "0.0";
  return { total, walk, blocked, pct };
}

export function updateMapStatsUI(conn = null) {
  const m = state.mapActive;
  if (!m) return;
  const s = computeLocalMapStats(m);
  $("mapStats").textContent = `${m.width}×${m.height} 格 · 🟢 可走 ${s.walk} (${s.pct}%) · 🔴 不可走 ${s.blocked} · 物件 ${m.props.length}`;
  const isl = conn?.islands != null ? ` · 连通区域: ${conn.islands}` : "";
  const errs = conn?.errors?.length
    ? `<div style="color:#f87171;margin-top:4px;">⚠ ${conn.errors.join("；")}</div>`
    : `<div style="color:#34d399;margin-top:4px;">✓ 出生点与传送阵均位于可走格且连通</div>`;
  $("mapConnBox").innerHTML = `
    <div><strong>格子统计：</strong>总计 ${s.total} 格${isl}</div>
    <div>🟢 可走格: <strong>${s.walk}</strong> (${s.pct}%) &nbsp;|&nbsp; 🔴 不可走: <strong>${s.blocked}</strong></div>
    <div>🏛 物件: ${m.props.length} &nbsp;|&nbsp; 📍 标记点: ${m.markers.length}</div>
    ${errs}
  `;
}

export function applyMapToolAt(gx, gy, isClickStart) {
  const m = state.mapActive;
  if (!m) return;
  const tool = state.mapTool;
  const bsz = Number($("mapBrushSize")?.value || 1);
  const half = Math.floor(bsz / 2);

  if (
    tool === "walkable" ||
    tool === "blocked" ||
    tool === "terrain" ||
    tool === "elev_up" ||
    tool === "elev_down"
  ) {
    const syncWalk = $("mapSyncWalk")?.checked ?? true;
    const tInfo = getTerrainInfo(state.mapTerrainId);
    if (!m.elevation) m.elevation = Array.from({ length: m.height }, () => Array(m.width).fill(1));
    for (let dy = 0; dy < bsz; dy++) {
      for (let dx = 0; dx < bsz; dx++) {
        const x = gx + dx - half;
        const y = gy + dy - half;
        if (x < 0 || y < 0 || x >= m.width || y >= m.height) continue;
        if (tool === "walkable") m.walkable[y][x] = 1;
        else if (tool === "blocked") m.walkable[y][x] = 0;
        else if (tool === "elev_up") m.elevation[y][x] = Math.min(5, (m.elevation[y][x] ?? 1) + 1);
        else if (tool === "elev_down") m.elevation[y][x] = Math.max(0, (m.elevation[y][x] ?? 1) - 1);
        else if (tool === "terrain") {
          m.tiles[y][x] = state.mapTerrainId;
          if (syncWalk) m.walkable[y][x] = tInfo.default_walkable;
        }
      }
    }
    updateMapStatsUI();
    drawMapCanvas();
    return;
  }

  if (!isClickStart) return;

  if (tool === "fill") {
    const targetT = m.tiles[gy][gx];
    const newT = state.mapTerrainId;
    const syncWalk = $("mapSyncWalk")?.checked ?? true;
    const tInfo = getTerrainInfo(newT);
    if (targetT === newT && !syncWalk) return;
    const seen = Array.from({ length: m.height }, () => Array(m.width).fill(false));
    const q = [[gx, gy]];
    seen[gy][gx] = true;
    while (q.length) {
      const [cx, cy] = q.shift();
      m.tiles[cy][cx] = newT;
      if (syncWalk) m.walkable[cy][cx] = tInfo.default_walkable;
      for (const [nx, ny] of [
        [cx + 1, cy],
        [cx - 1, cy],
        [cx, cy + 1],
        [cx, cy - 1],
      ]) {
        if (
          nx >= 0 &&
          ny >= 0 &&
          nx < m.width &&
          ny < m.height &&
          !seen[ny][nx] &&
          m.tiles[ny][nx] === targetT
        ) {
          seen[ny][nx] = true;
          q.push([nx, ny]);
        }
      }
    }
    updateMapStatsUI();
    drawMapCanvas();
  } else if (tool === "prop") {
    const blocks = $("mapPropBlocks")?.checked ?? true;
    const scale = Number($("mapPropScale")?.value || 1.15);
    const yaw_deg = Number($("mapPropYaw")?.value || 0);
    const fpStr = ($("mapPropFootprint")?.value || "1,1").split(",").map(Number);
    const footprint = [fpStr[0] || 1, fpStr[1] || 1];
    m.props = m.props.filter((p) => !(p.x === gx && p.y === gy));
    m.props.push({
      x: gx,
      y: gy,
      asset_id: state.mapPropAssetId,
      blocks,
      scale,
      yaw_deg,
      footprint,
      label: state.mapPropAssetId,
    });
    if (blocks) {
      const x0 = gx - Math.floor((footprint[0] - 1) / 2);
      const y0 = gy - Math.floor((footprint[1] - 1) / 2);
      for (let dy = 0; dy < footprint[1]; dy++) {
        for (let dx = 0; dx < footprint[0]; dx++) {
          const cx = x0 + dx;
          const cy = y0 + dy;
          if (cx >= 0 && cy >= 0 && cx < m.width && cy < m.height) m.walkable[cy][cx] = 0;
        }
      }
    }
    updateMapStatsUI();
    drawMapCanvas();
  } else if (tool === "marker") {
    const kind = $("mapMarkerKind").value;
    const label = $("mapMarkerLabel").value.trim() || kind;
    m.markers = m.markers.filter((mk) => !(mk.x === gx && mk.y === gy));
    m.markers.push({
      x: gx,
      y: gy,
      kind,
      label,
      target_map: kind === "portal" ? "map_changan_city" : "",
    });
    if (kind === "spawn" || kind === "portal") m.walkable[gy][gx] = 1;
    updateMapStatsUI();
    drawMapCanvas();
  } else if (tool === "erase") {
    m.props = m.props.filter((p) => !(p.x === gx && p.y === gy));
    m.markers = m.markers.filter((mk) => !(mk.x === gx && mk.y === gy));
    updateMapStatsUI();
    drawMapCanvas();
  } else if (tool === "path") {
    if (!state.mapPathStart) {
      state.mapPathStart = [gx, gy];
      state.mapPathCells = [];
      $("mapHoverStatus").textContent = `🧭 已选起点 (${gx}, ${gy}) — 请再点击目标格子测试可走寻路`;
      drawMapCanvas();
    } else {
      const start = state.mapPathStart;
      state.mapPathStart = null;
      api("/api/map/path", {
        method: "POST",
        body: JSON.stringify({ map: m, start, goal: [gx, gy] }),
      })
        .then((res) => {
          if (res.reachable) {
            state.mapPathCells = res.path || [];
            $("mapHoverStatus").textContent = `✓ 寻路连通！从 (${start[0]},${start[1]}) → (${gx},${gy}) 共 ${res.steps} 步（已自动绕开所有不可走格子）`;
            toast(`✓ 寻路连通：共 ${res.steps} 步`);
          } else {
            state.mapPathCells = [];
            $("mapHoverStatus").textContent = `✗ 无法到达！(${start[0]},${start[1]}) → (${gx},${gy}) 被不可走格子完全阻断`;
            toast("✗ 两点被不可走格子阻断，无法到达！", true);
          }
          drawMapCanvas();
        })
        .catch((e) => toast("寻路测试失败: " + e.message, true));
    }
  }
}

export function bindMapCanvasPointerEvents() {
  const canvas = $("mapCanvas");
  if (!canvas) return;
  let painting = false;
  let panning = false;
  let panLastX = 0;
  let panLastY = 0;
  const toCanvasPt = (e) => {
    const rect = canvas.getBoundingClientRect();
    const dpr = canvas.width / Math.max(1, rect.width);
    return [(e.clientX - rect.left) * dpr, (e.clientY - rect.top) * dpr];
  };
  canvas.addEventListener("contextmenu", (e) => e.preventDefault());
  canvas.addEventListener("pointerdown", (e) => {
    if (!state.mapActive) return;
    if (e.button === 2 || e.button === 1 || e.shiftKey) {
      panning = true;
      panLastX = e.clientX;
      panLastY = e.clientY;
      canvas.setPointerCapture(e.pointerId);
      return;
    }
    const [sx, sy] = toCanvasPt(e);
    const cell = screenToGrid(sx, sy, getMapGeom(canvas, state.mapActive), state.mapActive);
    if (cell) {
      if (state.mapTool !== "path") pushMapUndo();
      painting = true;
      applyMapToolAt(cell[0], cell[1], true);
      canvas.setPointerCapture(e.pointerId);
    }
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!state.mapActive) return;
    if (panning) {
      const dpr = canvas.width / Math.max(1, canvas.getBoundingClientRect().width);
      state.mapPanX += (e.clientX - panLastX) * dpr;
      state.mapPanY += (e.clientY - panLastY) * dpr;
      panLastX = e.clientX;
      panLastY = e.clientY;
      drawMapCanvas();
      return;
    }
    const [sx, sy] = toCanvasPt(e);
    const cell = screenToGrid(sx, sy, getMapGeom(canvas, state.mapActive), state.mapActive);
    state.mapHover = cell;
    if (cell) {
      const [gx, gy] = cell;
      const t = getTerrainInfo(state.mapActive.tiles[gy][gx]);
      const wStr = state.mapActive.walkable[gy][gx] ? "🟢 可走 (1)" : "🔴 不可走 (0)";
      if (painting) applyMapToolAt(gx, gy, false);
      $("mapHoverStatus").textContent = `坐标 (${gx}, ${gy}) · 地形: ${t.label} · 状态: ${wStr} · 左键拖动连续绘制 / 右键拖动平移`;
    }
    drawMapCanvas();
  });
  canvas.addEventListener("pointerup", () => {
    painting = false;
    panning = false;
  });
  canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      state.mapZoom = Math.max(0.55, Math.min(2.4, state.mapZoom * (e.deltaY > 0 ? 0.92 : 1.08)));
      drawMapCanvas();
    },
    { passive: false }
  );
}
