/**
 * 3D Workbench Direct Model Editor: part/bone picker, live transform sliders,
 * mirror toggle, per-part color/visibility, and debounced Rust /api/mutate pipeline.
 */

import { BONE_LABELS, state, $, toast, api, escapeHtml } from "../state.js";
import { renderExtraPartsList, bindExtraPartsEvents } from "./extra_parts.js";

let stageCtx = {
  pushUndoSnapshot: () => {},
  applyCompiledIR: () => {},
};

export function syncEngineHighlight() {
  if (!state.wbEngine) return;
  if (state.edMode === "part") {
    state.wbEngine.selectedPart = state.edSelected;
    state.wbEngine.selectedBone = null;
  } else if (state.edMode === "bone") {
    state.wbEngine.selectedPart = null;
    state.wbEngine.selectedBone = state.edSelected;
  } else {
    state.wbEngine.selectedPart = null;
    state.wbEngine.selectedBone = null;
  }
  const badge = $("wbPickBadge");
  if (state.edSelected) {
    badge.classList.add("active");
    if (state.edMode === "bone") {
      badge.textContent = `✨ 已选中骨骼组: ${BONE_LABELS[state.edSelected] || state.edSelected}（拖动右侧滑块整体缩放）`;
    } else {
      const partObj = (state.wbIr?.parts || []).find((p) => p.name === state.edSelected);
      const bStr = partObj ? ` · 骨骼: ${partObj.bone}` : "";
      badge.textContent = `✨ 已选中部件: ${state.edSelected}${bStr}（拖动右侧滑块微调大小/位置）`;
    }
  } else {
    badge.classList.remove("active");
    badge.textContent = "💡 点击 3D 模型任意部位即可直接选中并放大/缩小";
  }
}

export function renderEditorTargetList() {
  const q = ($("edSearch").value || "").trim().toLowerCase();
  const listEl = $("edTargetList");
  if (!state.wbIr) {
    listEl.innerHTML = "";
    return;
  }
  const bp = state.wbBp || {};
  if (state.edMode === "bone") {
    const bedits = bp.bone_edits || {};
    const bones = (state.wbIr.bone_order || []).filter(
      (b) => !q || b.toLowerCase().includes(q) || (BONE_LABELS[b] || "").toLowerCase().includes(q)
    );
    listEl.innerHTML = bones
      .map((b) => {
        const edited = Boolean(bedits[b]);
        const cnt = (state.wbIr.parts || []).filter((p) => p.bone === b).length;
        return `<button class="ed-list-item ${b === state.edSelected ? "active" : ""}" data-ed-target="${b}">
          <span>${edited ? '<span class="ed-dot"></span>' : ""}${escapeHtml(BONE_LABELS[b] || b)}</span>
          <span class="muted">${cnt} 部件</span>
        </button>`;
      })
      .join("");
  } else {
    const pedits = bp.part_edits || {};
    const visible = (state.wbIr.parts || []).map((p) => ({ name: p.name, bone: p.bone, hidden: false }));
    const hidden = (state.wbIr.hidden_parts || []).map((h) => ({ name: h.name, bone: h.bone, hidden: true }));
    const all = [...visible, ...hidden].filter(
      (p) => !q || p.name.toLowerCase().includes(q) || p.bone.toLowerCase().includes(q)
    );
    listEl.innerHTML = all
      .map((p) => {
        const edited = Boolean(pedits[p.name]);
        return `<button class="ed-list-item ${p.name === state.edSelected ? "active" : ""} ${p.hidden ? "is-hidden" : ""}" data-ed-target="${p.name}">
          <span>${edited ? '<span class="ed-dot"></span>' : ""}${escapeHtml(p.name)}</span>
          <span class="muted">${p.hidden ? "已隐藏" : p.bone}</span>
        </button>`;
      })
      .join("");
  }
}

export function setSliderVals(u, scl, pos, rot) {
  $("slUniform").value = u.toFixed(2);
  $("valUniform").textContent = `${u.toFixed(2)}x`;
  $("slSx").value = scl[0].toFixed(2);
  $("valSx").textContent = scl[0].toFixed(2);
  $("slSy").value = scl[1].toFixed(2);
  $("valSy").textContent = scl[1].toFixed(2);
  $("slSz").value = scl[2].toFixed(2);
  $("valSz").textContent = scl[2].toFixed(2);
  $("slPx").value = pos[0].toFixed(3);
  $("valPx").textContent = pos[0].toFixed(2);
  $("slPy").value = pos[1].toFixed(3);
  $("valPy").textContent = pos[1].toFixed(2);
  $("slPz").value = pos[2].toFixed(3);
  $("valPz").textContent = pos[2].toFixed(2);
  $("slRx").value = Math.round(rot[0]);
  $("valRx").textContent = `${Math.round(rot[0])}°`;
  $("slRy").value = Math.round(rot[1]);
  $("valRy").textContent = `${Math.round(rot[1])}°`;
  $("slRz").value = Math.round(rot[2]);
  $("valRz").textContent = `${Math.round(rot[2])}°`;
}

export function selectEditTarget(name) {
  state.edSelected = name;
  syncEngineHighlight();
  renderEditorTargetList();

  const bp = state.wbBp || {};
  const map = state.edMode === "bone" ? bp.bone_edits || {} : bp.part_edits || {};
  const cur = (name && map[name]) || {};

  const read3 = (v, def) => {
    if (typeof v === "number") return [v, v, v];
    if (Array.isArray(v) && v.length >= 3) {
      return [Number(v[0]) || def[0], Number(v[1]) || def[1], Number(v[2]) || def[2]];
    }
    return [...def];
  };
  const scl = read3(cur.scale, [1, 1, 1]);
  const pos = read3(cur.pos, [0, 0, 0]);
  const rot = read3(cur.rot, [0, 0, 0]);

  $("edSelLabel").textContent = name
    ? state.edMode === "bone"
      ? BONE_LABELS[name] || name
      : name
    : "未选中部位";
  const partObj = (state.wbIr?.parts || []).find((p) => p.name === name);
  $("edSelSub").textContent = name
    ? state.edMode === "bone"
      ? "骨骼整体缩放/位移"
      : `所属骨骼: ${partObj?.bone || "已隐藏"}`
    : "点击上方列表或直接点击 3D 模型";

  const avgScale = (scl[0] + scl[1] + scl[2]) / 3;
  setSliderVals(avgScale, scl, pos, rot);
  state.edColorCustom = cur.color || null;
  if (cur.color && /^#[0-9a-fA-F]{6}$/.test(cur.color)) {
    $("edColor").value = cur.color;
  }
  state.edHidden = Boolean(cur.hidden);
  $("edToggleHide").textContent = state.edHidden ? "👁 显示" : "👁 隐藏";

  const actBtn = $("edTargetList").querySelector(".ed-list-item.active");
  if (actBtn) actBtn.scrollIntoView({ block: "nearest" });
}

export function setEditorMode(mode) {
  state.edMode = mode;
  $("edModeBar")
    .querySelectorAll(".ed-mode")
    .forEach((b) => b.classList.toggle("active", b.dataset.mode === mode));
  const isExtra = mode === "extra";
  $("edSelectorSection").classList.toggle("hidden", isExtra);
  $("edInspector").classList.toggle("hidden", isExtra);
  $("edExtraPane").classList.toggle("hidden", !isExtra);
  $("edPartOnlyTools").classList.toggle("hidden", mode !== "part");

  if (mode === "extra") {
    renderExtraPartsList();
  } else {
    state.edSelected = null;
    syncEngineHighlight();
    renderEditorTargetList();
    if (mode === "bone" && state.wbIr && state.wbIr.bone_order && state.wbIr.bone_order.length) {
      const pref =
        state.wbIr.bone_order.find(
          (b) => b === "head" || b === "weapon_r" || b === "body" || b === "item_root"
        ) || state.wbIr.bone_order[0];
      selectEditTarget(pref);
    } else if (mode === "part" && state.wbIr && state.wbIr.parts && state.wbIr.parts.length) {
      const pref =
        state.wbIr.parts.find((p) => /crown|pauldron|head_base|blade|body/.test(p.name)) ||
        state.wbIr.parts[0];
      selectEditTarget(pref.name);
    }
  }
}

function buildCurrentEditPayload() {
  const edit = {
    scale: [Number($("slSx").value), Number($("slSy").value), Number($("slSz").value)],
    pos: [Number($("slPx").value), Number($("slPy").value), Number($("slPz").value)],
    rot: [Number($("slRx").value), Number($("slRy").value), Number($("slRz").value)],
  };
  if (state.edMode === "part") {
    if (state.edColorCustom) edit.color = state.edColorCustom;
    if (state.edHidden) edit.hidden = true;
  }
  return edit;
}

async function flushModelMutate() {
  state.edMutateTimer = null;
  if (state.edMutateInFlight || !state.edMutateQueued) return;
  const reqBody = state.edMutateQueued;
  state.edMutateQueued = null;
  state.edMutateInFlight = true;
  try {
    const t0 = performance.now();
    const res = await api("/api/mutate", {
      method: "POST",
      body: JSON.stringify({ yaml: $("wbYamlEditor").value, ...reqBody }),
    });
    const ms = Math.round(performance.now() - t0);
    $("wbYamlEditor").value = res.yaml;
    state.wbBp = res.blueprint;
    stageCtx.pushUndoSnapshot(res.yaml);
    stageCtx.applyCompiledIR(res.ir, true);
    $("wbStatus").textContent = `✓ 实时微调已更新 (${ms}ms · 点击「💾 保存」持久化，再点「⚡ 构建成品包」导出 2.5D/3D)`;
  } catch (e) {
    $("wbStatus").textContent = "✗ 微调失败: " + e.message;
  } finally {
    state.edMutateInFlight = false;
    if (state.edMutateQueued) scheduleModelMutate(state.edMutateQueued);
  }
}

export function scheduleModelMutate(reqBody) {
  state.edMutateQueued = reqBody;
  if (state.edMutateTimer) return;
  state.edMutateTimer = setTimeout(flushModelMutate, 40);
}

export function pushSliderEditNow() {
  if (!state.edSelected) return;
  const mirror = $("edMirror").checked;
  const edit = buildCurrentEditPayload();
  if (state.edMode === "bone") {
    scheduleModelMutate({ action: "set_bone_edit", bone: state.edSelected, edit, mirror });
  } else {
    scheduleModelMutate({ action: "set_part_edit", part: state.edSelected, edit, mirror });
  }
}

export function bindWorkbenchInspectorEvents(ctx) {
  stageCtx = { ...stageCtx, ...ctx };

  $("edModeBar").addEventListener("click", (e) => {
    const b = e.target.closest("[data-mode]");
    if (b) setEditorMode(b.dataset.mode);
  });
  $("edSearch").addEventListener("input", renderEditorTargetList);
  $("edTargetList").addEventListener("click", (e) => {
    const b = e.target.closest("[data-ed-target]");
    if (b) selectEditTarget(b.dataset.edTarget);
  });

  $("slUniform").addEventListener("input", () => {
    const u = Number($("slUniform").value);
    $("valUniform").textContent = `${u.toFixed(2)}x`;
    $("slSx").value = u.toFixed(2);
    $("valSx").textContent = u.toFixed(2);
    $("slSy").value = u.toFixed(2);
    $("valSy").textContent = u.toFixed(2);
    $("slSz").value = u.toFixed(2);
    $("valSz").textContent = u.toFixed(2);
    pushSliderEditNow();
  });

  for (const [sid, vid, fmt] of [
    ["slSx", "valSx", (v) => v.toFixed(2)],
    ["slSy", "valSy", (v) => v.toFixed(2)],
    ["slSz", "valSz", (v) => v.toFixed(2)],
    ["slPx", "valPx", (v) => v.toFixed(2)],
    ["slPy", "valPy", (v) => v.toFixed(2)],
    ["slPz", "valPz", (v) => v.toFixed(2)],
    ["slRx", "valRx", (v) => `${Math.round(v)}°`],
    ["slRy", "valRy", (v) => `${Math.round(v)}°`],
    ["slRz", "valRz", (v) => `${Math.round(v)}°`],
  ]) {
    $(sid).addEventListener("input", () => {
      $(vid).textContent = fmt(Number($(sid).value));
      if (sid.startsWith("slS")) {
        const avg = (Number($("slSx").value) + Number($("slSy").value) + Number($("slSz").value)) / 3;
        $("slUniform").value = avg.toFixed(2);
        $("valUniform").textContent = `${avg.toFixed(2)}x`;
      }
      pushSliderEditNow();
    });
  }

  $("edColor").addEventListener("input", () => {
    if (!state.edSelected || state.edMode !== "part") return;
    state.edColorCustom = $("edColor").value;
    pushSliderEditNow();
  });
  $("edClearColor").addEventListener("click", () => {
    if (!state.edSelected || state.edMode !== "part") return;
    state.edColorCustom = null;
    pushSliderEditNow();
  });
  $("edToggleHide").addEventListener("click", () => {
    if (!state.edSelected || state.edMode !== "part") return;
    state.edHidden = !state.edHidden;
    $("edToggleHide").textContent = state.edHidden ? "👁 显示" : "👁 隐藏";
    pushSliderEditNow();
  });
  $("edResetOne").addEventListener("click", () => {
    if (!state.edSelected) return;
    const mirror = $("edMirror").checked;
    setSliderVals(1, [1, 1, 1], [0, 0, 0], [0, 0, 0]);
    state.edColorCustom = null;
    state.edHidden = false;
    $("edToggleHide").textContent = "👁 隐藏";
    if (state.edMode === "bone") {
      scheduleModelMutate({ action: "reset_bone_edit", bone: state.edSelected });
    } else {
      scheduleModelMutate({ action: "reset_part_edit", part: state.edSelected, mirror });
    }
  });
  $("edResetAll").addEventListener("click", () => {
    setSliderVals(1, [1, 1, 1], [0, 0, 0], [0, 0, 0]);
    state.edColorCustom = null;
    state.edHidden = false;
    scheduleModelMutate({ action: "reset_all_edits" });
    toast("已清空全部部位/骨骼微调");
  });

  bindExtraPartsEvents({ ...stageCtx, setEditorMode, selectEditTarget });
}
