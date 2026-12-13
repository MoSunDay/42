/**
 * 3D / 2.5D Workbench Stage core: WebGL2 engine lifecycle, asset picker,
 * dye swatches, IR loading, YAML compile/save, and undo/redo history.
 */

import { createXianWebGLEngine } from "../../webgl_engine.js";
import { DYE_LABELS, state, $, toast, api, escapeHtml } from "../state.js";
import { refreshAll } from "../router.js";
import { renderExtraPartsList } from "./extra_parts.js";
import {
  setEditorMode,
  syncEngineHighlight,
  renderEditorTargetList,
  selectEditTarget,
  pushSliderEditNow,
} from "./inspector.js";
import { syncCharacterMakerFromBlueprint } from "./maker.js";
import { renderAnimEventsPanel, refreshAnimOverlay3D } from "./anim_events.js";

export function switchWorkbenchRightTab(tab) {
  $("wbRightTabs")
    .querySelectorAll(".rtab")
    .forEach((b) => b.classList.toggle("active", b.dataset.rtab === tab));
  $("wbPaneEditor").classList.toggle("hidden", tab !== "editor");
  $("wbPaneAnim")?.classList.toggle("hidden", tab !== "anim");
  $("wbPaneMaker")?.classList.toggle("hidden", tab !== "maker");
  $("wbYamlEditor").classList.toggle("hidden", tab !== "yaml");
  if (tab === "maker") syncCharacterMakerFromBlueprint();
  if (tab === "anim") renderAnimEventsPanel(true);
  else refreshAnimOverlay3D();
}

export function pushUndoSnapshot(yamlStr) {
  if (!yamlStr) return;
  if (state.wbUndo.length && state.wbUndo[state.wbUndo.length - 1] === yamlStr) return;
  state.wbUndo.push(yamlStr);
  if (state.wbUndo.length > 50) state.wbUndo.shift();
  state.wbRedo = [];
}

export function ensureWorkbenchEngine() {
  if (state.wbEngine) return;
  try {
    state.wbEngine = createXianWebGLEngine($("webglCanvas"));
    state.wbEngine.onFrameChange = (fi, total) => {
      $("wbFrameRange").max = Math.max(0, total - 1);
      $("wbFrameRange").value = fi;
      $("wbFrameLabel").textContent = `${fi + 1} / ${total}`;
      if (!$("wbPaneAnim")?.classList.contains("hidden")) renderAnimEventsPanel(false);
    };
    state.wbEngine.onPickPart = (hit) => {
      if (!hit) {
        selectEditTarget(null);
        return;
      }
      switchWorkbenchRightTab("editor");
      if (state.edMode === "bone") {
        selectEditTarget(hit.bone);
      } else {
        setEditorMode("part");
        selectEditTarget(hit.name);
      }
    };
    state.wbEngine.onGizmoDrag = (axis, delta, done) => {
      if (!state.edSelected) return;
      if (done) {
        pushUndoSnapshot($("wbYamlEditor").value);
        return;
      }
      const mode = state.wbEngine.gizmoMode || "move";
      if (mode === "move") {
        const map = { x: ["slPx", "valPx"], y: ["slPy", "valPy"], z: ["slPz", "valPz"] };
        const [slId, valId] = map[axis];
        const nv = Math.max(-0.35, Math.min(0.35, Number($(slId).value) + delta));
        $(slId).value = nv.toFixed(3);
        $(valId).textContent = nv.toFixed(2);
      } else {
        const map = { x: ["slSx", "valSx"], y: ["slSy", "valSy"], z: ["slSz", "valSz"] };
        const [slId, valId] = map[axis];
        const nv = Math.max(0.25, Math.min(2.4, Number($(slId).value) + delta * 2.2));
        $(slId).value = nv.toFixed(2);
        $(valId).textContent = nv.toFixed(2);
      }
      pushSliderEditNow();
    };
  } catch (e) {
    $("wbStatus").textContent = "WebGL2 初始化提示: " + e.message;
  }
}

export function renderWorkbenchList() {
  const q = ($("wbSearch").value || "").trim().toLowerCase();
  const list = state.assets.filter(
    (a) => !q || a.id.toLowerCase().includes(q) || a.name.toLowerCase().includes(q)
  );
  $("wbAssetList").innerHTML = list
    .map(
      (a) => `<button class="wb-item ${a.id === state.wbAssetId ? "active" : ""}" data-wb-id="${a.id}">
        <span>${escapeHtml(a.name)}</span>
        <span class="muted">${a.category}</span>
      </button>`
    )
    .join("");
}

export function renderDyeSwatches() {
  const presets = (state.overview && state.overview.dye_presets) || {};
  $("wbDyeSwatches").innerHTML = Object.entries(presets)
    .map(([key, cols]) => {
      const hex = cols.primary || "#4488cc";
      return `<button class="dye-btn" data-dye="${key}"><span class="dye-dot" style="background:${hex}"></span>${DYE_LABELS[key] || key}</button>`;
    })
    .join("");
}

export function applyCompiledIR(ir, preserveSelection = false) {
  if (!ir) return;
  state.wbIr = ir;
  $("wbTitle").textContent = `${ir.name} (${ir.asset_id})`;
  const st = ir.stats || {};
  $("wbStats").textContent = `${st.vertices || 0} verts · ${st.triangles || 0} tris · ${st.parts || 0} parts · ${st.bones || 0} bones`;

  const anims = Object.keys(ir.animations || {});
  const sel = $("wbAnimSelect");
  const prev = sel.value;
  sel.innerHTML = anims.map((a) => `<option value="${a}">${a}</option>`).join("");
  if (anims.includes(prev)) sel.value = prev;
  else if (anims.includes("idle")) sel.value = "idle";
  else if (anims.includes("play")) sel.value = "play";
  else if (anims.length) sel.value = anims[0];

  if (state.wbEngine) {
    state.wbEngine.loadIR(ir);
    if (sel.value) state.wbEngine.animName = sel.value;
  }
  renderEditorTargetList();
  if (state.edMode === "extra") renderExtraPartsList();
  if (!$("wbPaneAnim")?.classList.contains("hidden")) renderAnimEventsPanel(true);
  if (preserveSelection) syncEngineHighlight();
}

export async function loadWorkbenchAsset(id) {
  ensureWorkbenchEngine();
  try {
    const res = await api(`/api/asset/${encodeURIComponent(id)}`);
    state.wbAssetId = id;
    state.wbBp = res.blueprint || {};
    state.edSelected = null;
    $("wbYamlEditor").value = res.yaml || "";
    state.wbUndo = [res.yaml || ""];
    state.wbRedo = [];
    applyCompiledIR(res.ir, false);
    syncCharacterMakerFromBlueprint();
    renderWorkbenchList();
    setEditorMode(state.edMode);
    $("wbStatus").textContent = `已载入 ${id} — 直接点击左侧 3D 模型任意部位即可滑块放大/缩小`;
  } catch (e) {
    toast("载入资产失败: " + e.message, true);
  }
}

export async function compileWorkbenchYaml() {
  const yaml = $("wbYamlEditor").value;
  try {
    const t0 = performance.now();
    const res = await api("/api/compile", { method: "POST", body: JSON.stringify({ yaml }) });
    const ms = Math.round(performance.now() - t0);
    state.wbBp = res.blueprint || state.wbBp;
    applyCompiledIR(res.ir, true);
    if (state.edSelected) selectEditTarget(state.edSelected);
    $("wbStatus").textContent = `✓ Rust 编译成功 (${ms}ms)`;
  } catch (e) {
    $("wbStatus").textContent = "✗ 编译错误: " + e.message;
    toast("编译错误: " + e.message, true);
  }
}

export async function saveWorkbenchYaml() {
  if (!state.wbAssetId) return;
  const yaml = $("wbYamlEditor").value;
  try {
    const res = await api(`/api/save/${encodeURIComponent(state.wbAssetId)}`, {
      method: "POST",
      body: JSON.stringify({ yaml }),
    });
    applyCompiledIR(res.ir);
    $("wbStatus").textContent = `💾 已保存至 ${res.path}`;
    toast(`已保存 ${state.wbAssetId}`);
    refreshAll();
  } catch (e) {
    toast("保存失败: " + e.message, true);
  }
}

export async function performWbUndo() {
  if (state.wbUndo.length < 2) {
    toast("没有可撤销的历史记录");
    return;
  }
  const cur = state.wbUndo.pop();
  state.wbRedo.push(cur);
  const prev = state.wbUndo[state.wbUndo.length - 1];
  $("wbYamlEditor").value = prev;
  await compileWorkbenchYaml();
  toast("↶ 已撤销上一步模型微调");
}

export async function performWbRedo() {
  if (!state.wbRedo.length) {
    toast("没有可重做的操作");
    return;
  }
  const next = state.wbRedo.pop();
  state.wbUndo.push(next);
  $("wbYamlEditor").value = next;
  await compileWorkbenchYaml();
  toast("↷ 已重做模型微调");
}
