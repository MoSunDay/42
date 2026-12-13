/**
 * 3D / 2.5D Workbench Stage event bindings: compass, camera/render toggles,
 * combo animation bar, weapon tier switcher, dye previews, YAML & CUI bar.
 */

import { state, $, toast, api } from "../state.js";
import { triggerBuildSingleAsset } from "../router.js";
import {
  switchWorkbenchRightTab,
  pushUndoSnapshot,
  renderWorkbenchList,
  applyCompiledIR,
  loadWorkbenchAsset,
  compileWorkbenchYaml,
  saveWorkbenchYaml,
  performWbUndo,
  performWbRedo,
} from "./stage.js";
import { bindWorkbenchInspectorEvents } from "./inspector.js";
import { bindWorkbenchMakerEvents } from "./maker.js";
import { bindWorkbenchAnimEvents, renderAnimEventsPanel } from "./anim_events.js";

export function bindWorkbenchEvents() {
  $("wbSearch").addEventListener("input", renderWorkbenchList);
  $("wbAssetList").addEventListener("click", (e) => {
    const b = e.target.closest("[data-wb-id]");
    if (b) loadWorkbenchAsset(b.dataset.wbId);
  });
  $("wbCompass").addEventListener("click", (e) => {
    const b = e.target.closest("[data-yaw]");
    if (!b || !state.wbEngine) return;
    state.wbEngine.yawDeg = Number(b.dataset.yaw);
    $("wbCompass")
      .querySelectorAll("button")
      .forEach((x) => x.classList.toggle("active", x === b));
  });
  $("wbBtnOrtho").addEventListener("click", () => {
    if (!state.wbEngine) return;
    state.wbEngine.orthoMode = !state.wbEngine.orthoMode;
    $("wbBtnOrtho").textContent = state.wbEngine.orthoMode ? "2.5D 正交锁" : "3D 透视自由";
  });
  $("wbBtnGrid").addEventListener("click", () => {
    if (state.wbEngine) state.wbEngine.showGrid = !state.wbEngine.showGrid;
  });
  $("wbBtnOutline").addEventListener("click", () => {
    if (state.wbEngine) state.wbEngine.showOutline = !state.wbEngine.showOutline;
  });
  $("wbBtnUndo")?.addEventListener("click", performWbUndo);
  $("wbBtnRedo")?.addEventListener("click", performWbRedo);
  $("wbBtnGizmoMode")?.addEventListener("click", () => {
    if (!state.wbEngine) return;
    state.wbEngine.gizmoMode = state.wbEngine.gizmoMode === "move" ? "scale" : "move";
    $("wbBtnGizmoMode").textContent =
      state.wbEngine.gizmoMode === "move" ? "✥ 轴向:移动" : "⤢ 轴向:缩放";
    toast(
      `3D 视口坐标轴 Gizmo 已切换为【${state.wbEngine.gizmoMode === "move" ? "轴向平移" : "轴向缩放"}】模式`
    );
  });

  $("wbAnimSelect").addEventListener("change", () => {
    if (state.wbEngine) {
      state.wbEngine.stopCombo();
      state.wbEngine.setAnimSmooth($("wbAnimSelect").value, 0.14);
      $("wbBtnPlay").textContent = "⏸ 暂停";
      if (!$("wbPaneAnim")?.classList.contains("hidden")) renderAnimEventsPanel(true);
    }
  });
  $("wbComboBar")?.addEventListener("click", (e) => {
    if (!state.wbEngine) return;
    if (e.target.id === "wbBtnStopCombo") {
      state.wbEngine.stopCombo();
      if ($("wbComboStatus")) $("wbComboStatus").textContent = "已停止连招";
      return;
    }
    const b = e.target.closest("[data-combo]");
    if (!b) return;
    const seq = b.dataset.combo.split(",");
    state.wbEngine.onComboChange = (queue, idx) => {
      if (!queue.length) return;
      const cur = queue[idx];
      if ($("wbAnimSelect")) $("wbAnimSelect").value = cur;
      if ($("wbComboStatus")) {
        $("wbComboStatus").textContent = `▶ ${queue.map((x, i) => (i === idx ? `[${x}]` : x)).join(" → ")}`;
      }
    };
    const played = state.wbEngine.playCombo(seq);
    if (played.length) {
      $("wbBtnPlay").textContent = "⏸ 暂停";
      $("wbStatus").textContent = `🎬 连招平滑试放中: ${played.join(" → ")}`;
    } else {
      toast("当前模型未包含该连招所需动作", true);
    }
  });

  if ($("wbWeaponTierBar")) {
    let ignitedOn = false;
    let curTier = "C";
    $("wbWeaponTierBar").addEventListener("click", async (e) => {
      const tb = e.target.closest("[data-tier]");
      const isIg = e.target.id === "wbBtnIgnited";
      if (!tb && !isIg) return;
      if (!state.wbAssetId) return;
      if (tb) curTier = tb.dataset.tier;
      if (isIg) ignitedOn = !ignitedOn;
      try {
        const cmd = `tier ${curTier} ${ignitedOn ? "ignited" : "off"}`;
        const res = await api("/api/cui", {
          method: "POST",
          body: JSON.stringify({ command: cmd, active_id: state.wbAssetId }),
        });
        if (res.ir) applyCompiledIR(res.ir);
        if (res.yaml) $("wbYamlEditor").value = res.yaml;
        if ($("wbBtnIgnited")) $("wbBtnIgnited").classList.toggle("primary", ignitedOn);
        $("wbStatus").textContent = `⚔ 已切换神兵外显: ${curTier} 阶${ignitedOn ? " + Lv7+ 潜能引燃" : ""}`;
      } catch (err) {
        toast("神兵切换失败: " + err.message, true);
      }
    });
  }

  $("wbBtnPlay").addEventListener("click", () => {
    if (!state.wbEngine) return;
    const clip = (state.wbEngine.ir?.animations || {})[state.wbEngine.animName];
    if (clip && clip.loop === false && state.wbEngine.frameIdx >= clip.frames - 1) {
      state.wbEngine.frameIdx = 0;
      state.wbEngine._animAccum = 0;
      state.wbEngine.playing = true;
    } else {
      state.wbEngine.playing = !state.wbEngine.playing;
    }
    $("wbBtnPlay").textContent = state.wbEngine.playing ? "⏸ 暂停" : "▶ 播放";
  });
  $("wbFrameRange").addEventListener("input", () => {
    if (!state.wbEngine) return;
    state.wbEngine.playing = false;
    $("wbBtnPlay").textContent = "▶ 播放";
    state.wbEngine.frameIdx = Number($("wbFrameRange").value);
    if (!$("wbPaneAnim")?.classList.contains("hidden")) renderAnimEventsPanel(false);
  });
  $("wbDyeSwatches").addEventListener("click", async (e) => {
    const b = e.target.closest("[data-dye]");
    if (!b || !state.wbAssetId) return;
    try {
      const res = await api(`/api/dye/${encodeURIComponent(state.wbAssetId)}`, {
        method: "POST",
        body: JSON.stringify({ preset: b.dataset.dye, save: false }),
      });
      $("wbYamlEditor").value = res.yaml || $("wbYamlEditor").value;
      applyCompiledIR(res.ir);
      $("wbStatus").textContent = `🎨 已实时预览染色方案: ${b.dataset.dye}（点击保存写入磁盘）`;
    } catch (err) {
      toast("染色失败: " + err.message, true);
    }
  });

  $("wbBtnCompile").addEventListener("click", compileWorkbenchYaml);
  $("wbBtnSave").addEventListener("click", saveWorkbenchYaml);
  $("wbRightTabs").addEventListener("click", (e) => {
    const b = e.target.closest("[data-rtab]");
    if (b) switchWorkbenchRightTab(b.dataset.rtab);
  });
  $("wbBtnBuild").addEventListener("click", () => {
    if (state.wbAssetId) triggerBuildSingleAsset(state.wbAssetId, $("wbYamlEditor").value);
  });
  $("wbBtnExportWebGL").addEventListener("click", () => {
    if (!state.wbEngine) return;
    const url = state.wbEngine.exportWebGLSpriteSheet(128, 4);
    if (!url) return;
    const a = document.createElement("a");
    a.href = url;
    a.download = `${state.wbAssetId || "asset"}_webgl_sheet.png`;
    a.click();
  });

  $("wbYamlEditor").addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
      e.preventDefault();
      compileWorkbenchYaml();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      saveWorkbenchYaml();
    }
  });

  const execWbCui = async () => {
    const cmd = $("wbCuiInput").value.trim();
    if (!cmd) return;
    try {
      const res = await fetch("/api/cui", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ command: cmd, active_id: state.wbAssetId, yaml: $("wbYamlEditor").value }),
      }).then((r) => r.json());
      $("wbStatus").textContent = res.output || "";
      if (res.yaml) $("wbYamlEditor").value = res.yaml;
      if (res.ir) applyCompiledIR(res.ir);
      $("wbCuiInput").value = "";
    } catch (e) {
      toast("CUI 执行失败: " + e.message, true);
    }
  };
  $("wbCuiRun").addEventListener("click", execWbCui);
  $("wbCuiInput").addEventListener("keydown", (e) => {
    if (e.key === "Enter") execWbCui();
  });

  const ctx = { pushUndoSnapshot, applyCompiledIR };
  bindWorkbenchInspectorEvents(ctx);
  bindWorkbenchMakerEvents(ctx);
  bindWorkbenchAnimEvents(ctx);
}
