/**
 * 2.5D Isometric & 2D Top-Down Map Canvas Renderer, terrain palette definitions,
 * and grid/screen coordinate projection helpers.
 */

import { state, $ } from "../state.js";

export const DEFAULT_TERRAINS = [
  { id: 0, key: "void", label: "虚空/边界", default_walkable: 0, color: "#111827", border: "#1F2937" },
  { id: 1, key: "flagstone", label: "青石仙砖", default_walkable: 1, color: "#7B8794", border: "#9AA5B1" },
  { id: 2, key: "grass_jade", label: "翠苔草玉", default_walkable: 1, color: "#388E67", border: "#52B788" },
  { id: 3, key: "longgong_sea", label: "沧海玉晶", default_walkable: 1, color: "#0B84B8", border: "#38BDF8" },
  { id: 4, key: "kunlun_frost", label: "霜雪玄冰", default_walkable: 1, color: "#7CB5EC", border: "#DBEAFE" },
  { id: 5, key: "volcanic_obsidian", label: "黑曜战纹", default_walkable: 1, color: "#3B4252", border: "#64748B" },
  { id: 6, key: "water", label: "灵泉水域", default_walkable: 0, color: "#0E7490", border: "#22D3EE" },
  { id: 7, key: "cliff", label: "峻崖峭壁", default_walkable: 0, color: "#4B3E35", border: "#786254" },
  { id: 8, key: "jade_marble", label: "汉白仙玉", default_walkable: 1, color: "#D6DCE5", border: "#F1F5F9" },
  { id: 9, key: "dirt_path", label: "古道黄土", default_walkable: 1, color: "#9C7B56", border: "#C4A47C" },
  { id: 10, key: "flower_meadow", label: "桃源花甸", default_walkable: 1, color: "#4DA674", border: "#F472B6" },
  { id: 11, key: "bamboo_moss", label: "幽篁竹径", default_walkable: 1, color: "#2D6A4F", border: "#52B788" },
  { id: 12, key: "youming_slate", label: "幽冥玄砖", default_walkable: 1, color: "#312E4F", border: "#6D28D9" },
  { id: 13, key: "shallow_water", label: "浅溪汀步", default_walkable: 1, color: "#38BDF8", border: "#7DD3FC" },
  { id: 14, key: "lava_river", label: "赤焰熔岩", default_walkable: 0, color: "#EA580C", border: "#FACC15" },
  { id: 15, key: "wood_bridge", label: "朱漆灵桥", default_walkable: 1, color: "#A16207", border: "#D97706" },
];

export function getTerrainInfo(id) {
  const list = state.mapTerrains.length ? state.mapTerrains : DEFAULT_TERRAINS;
  return list.find((t) => t.id === id) || list[0];
}

export function getMapSprite(assetId) {
  if (state.mapSpriteCache[assetId]) return state.mapSpriteCache[assetId];
  const img = new Image();
  img.onload = () => drawMapCanvas();
  img.src = `/dist/${assetId}/preview.png`;
  state.mapSpriteCache[assetId] = img;
  return img;
}

export function getMapGeom(canvas, m) {
  const w = canvas.width;
  const h = canvas.height;
  if (state.mapViewIso) {
    const baseHw = Math.max(
      14,
      Math.min(34, Math.floor((w * 0.44) / Math.max(1, (m.width + m.height) * 0.52)))
    );
    const hw = baseHw * state.mapZoom;
    const hh = hw * 0.5;
    const ox = w * 0.5 + (m.height - m.width) * hw * 0.5 + state.mapPanX;
    const oy = h * 0.5 - (m.width + m.height) * hh * 0.5 + 16 + state.mapPanY;
    return { iso: true, hw, hh, ox, oy };
  }
  const cell =
    Math.max(14, Math.min(40, Math.floor(Math.min((w - 60) / m.width, (h - 60) / m.height)))) *
    state.mapZoom;
  const ox = (w - m.width * cell) * 0.5 + state.mapPanX;
  const oy = (h - m.height * cell) * 0.5 + state.mapPanY;
  return { iso: false, cell, ox, oy };
}

export function gridToScreen(gx, gy, g) {
  if (g.iso) {
    return [g.ox + (gx - gy) * g.hw, g.oy + (gx + gy) * g.hh];
  }
  return [g.ox + (gx + 0.5) * g.cell, g.oy + (gy + 0.5) * g.cell];
}

export function screenToGrid(sx, sy, g, m) {
  let gx;
  let gy;
  if (g.iso) {
    const dx = (sx - g.ox) / g.hw;
    const dy = (sy - g.oy) / g.hh;
    gx = Math.round((dx + dy) * 0.5);
    gy = Math.round((dy - dx) * 0.5);
  } else {
    gx = Math.floor((sx - g.ox) / g.cell);
    gy = Math.floor((sy - g.oy) / g.cell);
  }
  if (gx < 0 || gy < 0 || gx >= m.width || gy >= m.height) return null;
  return [gx, gy];
}

export function drawMapCanvas() {
  const canvas = $("mapCanvas");
  const m = state.mapActive;
  if (!canvas || !m) return;
  const rect = canvas.getBoundingClientRect();
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const tw = Math.max(300, Math.round(rect.width * dpr));
  const th = Math.max(240, Math.round(rect.height * dpr));
  if (canvas.width !== tw || canvas.height !== th) {
    canvas.width = tw;
    canvas.height = th;
  }
  const ctx = canvas.getContext("2d");
  ctx.clearRect(0, 0, canvas.width, canvas.height);

  const g = getMapGeom(canvas, m);
  const showWalk = $("mapShowWalk")?.checked ?? false;
  const showElev = $("mapShowElev")?.checked ?? true;
  const showGrid = $("mapShowGrid")?.checked ?? true;
  const showProps = $("mapShowProps")?.checked ?? true;
  const elevStep = g.iso && showElev ? g.hh * 0.72 : 0;

  // 1. Draw 2.5D Extruded Terrain + Elevation + Walkable/Blocked Overlay
  for (let y = 0; y < m.height; y++) {
    for (let x = 0; x < m.width; x++) {
      const tid = m.tiles[y][x];
      const elev = m.elevation?.[y]?.[x] ?? 1;
      const walk = m.walkable[y][x] !== 0;
      const tSpec = getTerrainInfo(tid);
      const [cx, baseCy] = gridToScreen(x, y, g);
      const cy = baseCy - (g.iso && showElev ? elev * elevStep : 0);

      if (g.iso && showElev && elev > 0 && tid !== 0) {
        const wallH = (elev + 1) * elevStep;
        ctx.fillStyle = "rgba(15, 23, 42, 0.42)";
        ctx.beginPath();
        ctx.moveTo(cx - g.hw, cy);
        ctx.lineTo(cx, cy + g.hh);
        ctx.lineTo(cx, cy + g.hh + wallH);
        ctx.lineTo(cx - g.hw, cy + wallH);
        ctx.closePath();
        ctx.fill();
        ctx.fillStyle = "rgba(9, 13, 24, 0.62)";
        ctx.beginPath();
        ctx.moveTo(cx, cy + g.hh);
        ctx.lineTo(cx + g.hw, cy);
        ctx.lineTo(cx + g.hw, cy + wallH);
        ctx.lineTo(cx, cy + g.hh + wallH);
        ctx.closePath();
        ctx.fill();
      }

      ctx.beginPath();
      if (g.iso) {
        ctx.moveTo(cx, cy - g.hh);
        ctx.lineTo(cx + g.hw, cy);
        ctx.lineTo(cx, cy + g.hh);
        ctx.lineTo(cx - g.hw, cy);
        ctx.closePath();
      } else {
        ctx.rect(cx - g.cell * 0.5, cy - g.cell * 0.5, g.cell, g.cell);
      }
      ctx.fillStyle = tSpec.color;
      ctx.fill();
      if (elev >= 2 && tid !== 7) {
        ctx.fillStyle = elev >= 3 ? "rgba(255,250,235,0.18)" : "rgba(255,250,235,0.09)";
        ctx.fill();
      }
      if ((x + y) % 2 === 1) {
        ctx.fillStyle = "rgba(0,0,0,0.08)";
        ctx.fill();
      }

      if (showWalk) {
        ctx.fillStyle = walk ? "rgba(34, 197, 94, 0.25)" : "rgba(239, 68, 68, 0.44)";
        ctx.fill();
        if (!walk) {
          ctx.strokeStyle = "rgba(254, 202, 202, 0.85)";
          ctx.lineWidth = Math.max(1.2, 1.3 * dpr);
          const rx = g.iso ? g.hw * 0.42 : g.cell * 0.3;
          const ry = g.iso ? g.hh * 0.42 : g.cell * 0.3;
          ctx.beginPath();
          ctx.moveTo(cx - rx, cy - ry);
          ctx.lineTo(cx + rx, cy + ry);
          ctx.moveTo(cx + rx, cy - ry);
          ctx.lineTo(cx - rx, cy + ry);
          ctx.stroke();
        }
      }

      if (showGrid) {
        ctx.strokeStyle = showWalk
          ? walk
            ? "rgba(134, 239, 172, 0.35)"
            : "rgba(252, 165, 165, 0.50)"
          : "rgba(255, 255, 255, 0.14)";
        ctx.lineWidth = 1;
        ctx.stroke();
      }
    }
  }

  const elevLiftAt = (gx, gy) => {
    if (!g.iso || !showElev) return 0;
    const e = m.elevation?.[gy]?.[gx] ?? 1;
    return e * elevStep;
  };

  // 2. Draw A* / BFS Shortest Walkable Path Test Line
  if (state.mapPathCells.length >= 2) {
    ctx.strokeStyle = "#fde047";
    ctx.lineWidth = 4 * dpr;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    state.mapPathCells.forEach(([px, py], i) => {
      const [sx, baseSy] = gridToScreen(px, py, g);
      const sy = baseSy - elevLiftAt(px, py);
      if (i === 0) ctx.moveTo(sx, sy);
      else ctx.lineTo(sx, sy);
    });
    ctx.stroke();
    state.mapPathCells.forEach(([px, py]) => {
      const [sx, baseSy] = gridToScreen(px, py, g);
      const sy = baseSy - elevLiftAt(px, py);
      ctx.fillStyle = "#fef9c3";
      ctx.beginPath();
      ctx.arc(sx, sy, 3.2 * dpr, 0, Math.PI * 2);
      ctx.fill();
    });
  } else if (state.mapPathStart) {
    const [sx, baseSy] = gridToScreen(state.mapPathStart[0], state.mapPathStart[1], g);
    const sy = baseSy - elevLiftAt(state.mapPathStart[0], state.mapPathStart[1]);
    ctx.strokeStyle = "#fde047";
    ctx.lineWidth = 2.5 * dpr;
    ctx.beginPath();
    ctx.arc(sx, sy, 8 * dpr, 0, Math.PI * 2);
    ctx.stroke();
  }

  // 3. Draw Placed 2.5D Props sorted back-to-front by (x + y)
  if (showProps && m.props.length) {
    const sorted = [...m.props].sort((a, b) => a.x + a.y - (b.x + b.y) || a.y - b.y);
    for (const p of sorted) {
      const [cx, baseCy] = gridToScreen(p.x, p.y, g);
      const cy = baseCy - elevLiftAt(p.x, p.y);
      const sp = getMapSprite(p.asset_id);
      const sz = (g.iso ? g.hw * 2.5 : g.cell * 1.45) * (p.scale || 1.0);
      ctx.fillStyle = "rgba(8, 12, 22, 0.34)";
      ctx.beginPath();
      ctx.ellipse(cx, cy + g.hh * 0.12, sz * 0.28, sz * 0.12, 0, 0, Math.PI * 2);
      ctx.fill();
      if (sp.complete && sp.naturalWidth > 0) {
        ctx.drawImage(sp, cx - sz * 0.5, cy - sz * 0.8, sz, sz);
      } else {
        ctx.fillStyle = "#eab308";
        ctx.fillRect(cx - 6 * dpr, cy - 12 * dpr, 12 * dpr, 12 * dpr);
      }
    }
  }

  // 4. Draw Markers (Spawn / Portal / NPC / Boss / Guild Flag)
  const mkColors = {
    spawn: "#facc15",
    portal: "#38bdf8",
    npc: "#a78bfa",
    boss: "#f43f5e",
    guild_flag: "#fb923c",
  };
  for (const mk of m.markers || []) {
    const [cx, baseCy] = gridToScreen(mk.x, mk.y, g);
    const cy = baseCy - elevLiftAt(mk.x, mk.y);
    const col = mkColors[mk.kind] || "#facc15";
    ctx.fillStyle = col;
    ctx.strokeStyle = "#0b0f1a";
    ctx.lineWidth = 2 * dpr;
    ctx.beginPath();
    ctx.arc(cx, cy, 7 * dpr, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    if (mk.label) {
      ctx.font = `bold ${Math.round(11 * dpr)}px sans-serif`;
      ctx.textAlign = "center";
      ctx.fillStyle = "rgba(9,13,24,0.82)";
      const tw = ctx.measureText(mk.label).width + 8 * dpr;
      ctx.fillRect(cx - tw * 0.5, cy - 23 * dpr, tw, 14 * dpr);
      ctx.fillStyle = "#fef9c3";
      ctx.fillText(mk.label, cx, cy - 12 * dpr);
    }
  }

  // 5. Hover Cursor Brush Footprint Highlight
  if (state.mapHover) {
    const [hx, hy] = state.mapHover;
    const isBrush =
      state.mapTool === "walkable" ||
      state.mapTool === "blocked" ||
      state.mapTool === "terrain" ||
      state.mapTool === "elev_up" ||
      state.mapTool === "elev_down";
    const bsz = isBrush ? Number($("mapBrushSize")?.value || 1) : 1;
    const half = Math.floor(bsz / 2);
    ctx.strokeStyle = "#fde68a";
    ctx.lineWidth = 2.2 * dpr;
    for (let dy = 0; dy < bsz; dy++) {
      for (let dx = 0; dx < bsz; dx++) {
        const cx0 = hx + dx - half;
        const cy0 = hy + dy - half;
        if (cx0 < 0 || cy0 < 0 || cx0 >= m.width || cy0 >= m.height) continue;
        const [cx, baseCy] = gridToScreen(cx0, cy0, g);
        const cy = baseCy - elevLiftAt(cx0, cy0);
        ctx.beginPath();
        if (g.iso) {
          ctx.moveTo(cx, cy - g.hh);
          ctx.lineTo(cx + g.hw, cy);
          ctx.lineTo(cx, cy + g.hh);
          ctx.lineTo(cx - g.hw, cy);
          ctx.closePath();
        } else {
          ctx.rect(cx - g.cell * 0.5, cy - g.cell * 0.5, g.cell, g.cell);
        }
        ctx.stroke();
      }
    }
  }
}
