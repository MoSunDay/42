/**
 * Interactive 2.5D Map Editor catalog, palettes, persistence, SSR hydration,
 * and toolbar/pointer event bindings.
 */

import { state, $, toast, api } from "../state.js";
import { DEFAULT_TERRAINS, drawMapCanvas } from "./canvas.js";
import {
  cloneMapObj,
  pushMapUndo,
  updateMapStatsUI,
  bindMapCanvasPointerEvents,
} from "./tools.js";

export function renderMapList() {
  const el = $("mapList");
  if (!el) return;
  el.innerHTML = state.mapList
    .map((m) => {
      const act = state.mapActive && state.mapActive.id === m.id ? "active" : "";
      const zCol = m.zone_type === "safe" ? "#34d399" : "#f87171";
      const zLbl = m.zone_type === "safe" ? "安全" : m.zone_type === "pvp" ? "PVP" : "帮战";
      return `<button class="wb-item ${act}" data-map-id="${m.id}">
        <span style="font-size:10px;font-weight:700;color:${zCol};min-width:26px;">${zLbl}</span>
        <span style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${m.name}</span>
        <span class="muted" style="font-size:10px;">${m.width}×${m.height}</span>
      </button>`;
    })
    .join("");
}

export function renderMapTerrainPalette() {
  const el = $("mapTerrainGrid");
  if (!el) return;
  const list = state.mapTerrains.length ? state.mapTerrains : DEFAULT_TERRAINS;
  el.innerHTML = list
    .map((t) => {
      const act = t.id === state.mapTerrainId ? "active" : "";
      const wMark = t.default_walkable ? "🟢" : "🔴";
      return `<button class="map-terrain-btn ${act}" data-tid="${t.id}">
        <span class="map-sw" style="background:${t.color};border-color:${t.border};"></span>
        <span style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${t.label}</span>
        <span style="font-size:9px;">${wMark}</span>
      </button>`;
    })
    .join("");
}

export function renderMapPropPicker() {
  const el = $("mapPropPicker");
  if (!el) return;
  const candidates = (state.assets || []).filter(
    (a) => (a.category === "scene" && !a.id.startsWith("scene_tile_")) || a.category === "npc"
  );
  el.innerHTML = candidates
    .map((a) => {
      const act = a.id === state.mapPropAssetId ? "active" : "";
      return `<button class="map-prop-card ${act}" data-prop-id="${a.id}" title="${a.name} (${a.id})">
        <img src="/dist/${a.id}/preview.png" alt="${a.name}" loading="lazy">
        <span style="max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${a.name}</span>
      </button>`;
    })
    .join("");
}

export function applyLoadedMap(m, conn) {
  state.mapActive = cloneMapObj(m);
  state.mapUndo = [cloneMapObj(m)];
  state.mapRedo = [];
  state.mapPathStart = null;
  state.mapPathCells = [];
  state.mapPanX = 0;
  state.mapPanY = 0;
  state.mapZoom = 1.0;

  $("mapTitle").textContent = `${m.name} (${m.id})`;
  $("mapPropName").value = m.name || "";
  $("mapPropZone").value = m.zone_type || "safe";
  $("mapPropBgm").value = m.bgm || "bgm_changan_city";
  if ($("mapPropWeather")) $("mapPropWeather").value = m.atmosphere?.weather || "none";
  if (!state.mapActive.elevation) {
    state.mapActive.elevation = Array.from({ length: m.height }, () => Array(m.width).fill(1));
  }
  $("mapExportLinks").innerHTML = `
    <a class="chip" href="/dist/maps/${m.id}/map.json" target="_blank">map.json ↗</a>
    <a class="chip" href="/dist/maps/${m.id}/preview.png" target="_blank">2.5D预览图 ↗</a>
    <a class="chip" href="/dist/maps/${m.id}/minimap.png" target="_blank">小地图 ↗</a>
    <a class="chip" href="/dist/maps/${m.id}/collision.png" target="_blank">可走/不可走图 ↗</a>
  `;
  updateMapStatsUI(conn);
  renderMapList();
  requestAnimationFrame(() => drawMapCanvas());
}

export async function loadMapDetail(id) {
  try {
    const res = await api(`/api/map/${encodeURIComponent(id)}`);
    if (res.terrains) state.mapTerrains = res.terrains;
    applyLoadedMap(res.map, res.connectivity);
    $("mapHoverStatus").textContent = `已加载地图 ${id} (${res.map.width}×${res.map.height}) — 直接在画布上左键拖动绘制可走/不可走格子`;
  } catch (e) {
    toast("加载地图失败: " + e.message, true);
  }
}

export async function loadMapsCatalog() {
  try {
    const res = await api("/api/maps");
    state.mapList = res.maps || [];
    state.mapTerrains = res.terrains || DEFAULT_TERRAINS;
    renderMapList();
    renderMapTerrainPalette();
    renderMapPropPicker();
    if (!state.mapActive && state.mapList.length) {
      await loadMapDetail(state.mapList[0].id);
    }
  } catch (e) {
    toast("加载地图列表失败: " + e.message, true);
  }
}

export async function initMapEditorIfNeeded() {
  renderMapTerrainPalette();
  renderMapPropPicker();
  if (!state.mapList.length) {
    await loadMapsCatalog();
  } else {
    renderMapList();
    if (!state.mapActive && state.mapList.length) {
      await loadMapDetail(state.mapList[0].id);
    } else {
      requestAnimationFrame(() => drawMapCanvas());
    }
  }
}

export async function saveActiveMap() {
  const m = state.mapActive;
  if (!m) return;
  m.name = $("mapPropName").value.trim() || m.name;
  m.zone_type = $("mapPropZone").value;
  m.bgm = $("mapPropBgm").value;
  if ($("mapPropWeather")) {
    m.atmosphere = m.atmosphere || {};
    m.atmosphere.weather = $("mapPropWeather").value;
  }
  $("mapHoverStatus").textContent = "⏳ 正在保存地图并由 Rust 渲染 preview.png / collision.png / map.json...";
  try {
    const res = await api(`/api/map/save/${encodeURIComponent(m.id)}`, {
      method: "POST",
      body: JSON.stringify({ map: m }),
    });
    updateMapStatsUI(res.connectivity);
    $("mapHoverStatus").textContent = `✓ 已保存并导出 ${m.id} (${res.report?.duration_ms || 0}ms · 可走 ${res.report?.walkable_cells} / 不可走 ${res.report?.blocked_cells})`;
    toast(`✓ 地图 '${m.name}' 已保存并生成 map.json + 可走碰撞图`);
    loadMapsCatalog();
  } catch (e) {
    toast("保存地图失败: " + e.message, true);
  }
}

export function hydrateMapBoot(boot) {
  if (!boot?.maps?.maps) return;
  state.mapList = boot.maps.maps;
  state.mapTerrains = boot.maps.terrains || DEFAULT_TERRAINS;
  renderMapList();
  renderMapTerrainPalette();
  renderMapPropPicker();
  const mf = boot.map_first;
  if (mf && mf.ok && mf.map) {
    applyLoadedMap(mf.map, mf.connectivity);
  }
}

export function bindMapEditorEvents() {
  $("mapList")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-map-id]");
    if (btn) loadMapDetail(btn.dataset.mapId);
  });
  $("mapTerrainGrid")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-tid]");
    if (!btn) return;
    state.mapTerrainId = Number(btn.dataset.tid);
    state.mapTool = "terrain";
    $("mapToolBar")
      .querySelectorAll(".map-tool")
      .forEach((b) => b.classList.toggle("active", b.dataset.tool === "terrain"));
    renderMapTerrainPalette();
  });
  $("mapPropPicker")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-prop-id]");
    if (!btn) return;
    state.mapPropAssetId = btn.dataset.propId;
    state.mapTool = "prop";
    $("mapToolBar")
      .querySelectorAll(".map-tool")
      .forEach((b) => b.classList.toggle("active", b.dataset.tool === "prop"));
    renderMapPropPicker();
  });
  $("mapToolBar")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-tool]");
    if (!btn) return;
    state.mapTool = btn.dataset.tool;
    $("mapToolBar")
      .querySelectorAll(".map-tool")
      .forEach((b) => b.classList.toggle("active", b === btn));
  });
  ["mapShowWalk", "mapShowElev", "mapShowGrid", "mapShowProps"].forEach((id) => {
    $(id)?.addEventListener("change", () => drawMapCanvas());
  });
  $("mapBtnViewMode")?.addEventListener("click", () => {
    state.mapViewIso = !state.mapViewIso;
    $("mapBtnViewMode").textContent = state.mapViewIso ? "◇ 2.5D 等距" : "▦ 2D 俯视网格";
    state.mapPanX = 0;
    state.mapPanY = 0;
    drawMapCanvas();
  });
  $("mapBtnSave")?.addEventListener("click", saveActiveMap);
  $("mapBtnUndo")?.addEventListener("click", () => {
    if (state.mapUndo.length < 2) return toast("没有可撤销的地图操作");
    state.mapRedo.push(state.mapUndo.pop());
    state.mapActive = cloneMapObj(state.mapUndo[state.mapUndo.length - 1]);
    updateMapStatsUI();
    drawMapCanvas();
  });
  $("mapBtnRedo")?.addEventListener("click", () => {
    if (!state.mapRedo.length) return toast("没有可重做的操作");
    const next = state.mapRedo.pop();
    state.mapUndo.push(cloneMapObj(next));
    state.mapActive = cloneMapObj(next);
    updateMapStatsUI();
    drawMapCanvas();
  });
  $("mapBtnAllWalk")?.addEventListener("click", () => {
    if (!state.mapActive) return;
    pushMapUndo();
    for (let y = 0; y < state.mapActive.height; y++) {
      for (let x = 0; x < state.mapActive.width; x++) state.mapActive.walkable[y][x] = 1;
    }
    updateMapStatsUI();
    drawMapCanvas();
  });
  $("mapBtnBorderBlock")?.addEventListener("click", () => {
    if (!state.mapActive) return;
    pushMapUndo();
    const m = state.mapActive;
    for (let x = 0; x < m.width; x++) {
      m.tiles[0][x] = 7;
      m.walkable[0][x] = 0;
      m.tiles[m.height - 1][x] = 7;
      m.walkable[m.height - 1][x] = 0;
    }
    for (let y = 0; y < m.height; y++) {
      m.tiles[y][0] = 7;
      m.walkable[y][0] = 0;
      m.tiles[y][m.width - 1] = 7;
      m.walkable[y][m.width - 1] = 0;
    }
    updateMapStatsUI();
    drawMapCanvas();
  });
  $("mapBtnSyncProps")?.addEventListener("click", () => {
    if (!state.mapActive) return;
    pushMapUndo();
    for (const p of state.mapActive.props) {
      if (p.blocks && p.y < state.mapActive.height && p.x < state.mapActive.width) {
        state.mapActive.walkable[p.y][p.x] = 0;
      }
    }
    updateMapStatsUI();
    drawMapCanvas();
    toast("✓ 已将所有阻挡物件所在格子同步设为不可走");
  });
  $("mapBtnClearPath")?.addEventListener("click", () => {
    state.mapPathStart = null;
    state.mapPathCells = [];
    drawMapCanvas();
  });
  $("mapBtnBatch")?.addEventListener("click", async () => {
    try {
      const res = await api("/api/map/batch", { method: "POST" });
      toast(`✓ 已重新导出全部 ${res.count} 张地图包并更新 assets_manifest.json`);
      loadMapsCatalog();
    } catch (e) {
      toast("批量导出失败: " + e.message, true);
    }
  });
  $("mapBtnNew")?.addEventListener("click", () => $("modalNewMap").classList.remove("hidden"));
  $("btnConfirmNewMap")?.addEventListener("click", async () => {
    const id = $("newMapId").value.trim();
    if (!id) return toast("请填写地图 ID", true);
    try {
      const res = await api("/api/map/new", {
        method: "POST",
        body: JSON.stringify({
          id,
          name: $("newMapName").value.trim() || id,
          width: Number($("newMapW").value) || 22,
          height: Number($("newMapH").value) || 16,
          zone_type: $("newMapZone").value,
          base_tile: Number($("newMapBaseTile").value) || 1,
          bgm: $("newMapBgm").value,
        }),
      });
      $("modalNewMap").classList.add("hidden");
      toast(`✓ 已创建新地图 '${res.id}'`);
      await loadMapsCatalog();
      await loadMapDetail(res.id);
    } catch (e) {
      toast("创建地图失败: " + e.message, true);
    }
  });

  bindMapCanvasPointerEvents();
}
