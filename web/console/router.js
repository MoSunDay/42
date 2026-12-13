/**
 * Tab routing, shared cross-module action dispatch, global data hydration,
 * and keyboard shortcuts for XianForge Studio Console.
 */

import { TAB_TITLES, state, $, toast, api } from "./state.js";

const handlers = {};

export function registerHandlers(map) {
  Object.assign(handlers, map);
}

export function switchTab(tab) {
  state.activeTab = tab;
  document.querySelectorAll(".nav-item").forEach((b) =>
    b.classList.toggle("active", b.dataset.tab === tab)
  );
  document.querySelectorAll(".tab-panel").forEach((p) =>
    p.classList.toggle("active", p.id === `tab-${tab}`)
  );
  $("pageTitle").textContent = TAB_TITLES[tab] || tab;

  if (tab === "workbench") {
    handlers.ensureWorkbenchEngine?.();
    if (!state.wbAssetId && state.assets.length) {
      handlers.loadWorkbenchAsset?.(state.assets[0].id);
    }
  } else if (tab === "items") {
    handlers.initItemWorkshopIfNeeded?.();
  } else if (tab === "paperdoll") {
    handlers.initPaperdollStudioIfNeeded?.();
  } else if (tab === "vfx") {
    handlers.initVfxStudioIfNeeded?.();
  } else if (tab === "map") {
    handlers.initMapEditorIfNeeded?.();
  } else if (tab === "audio") {
    handlers.loadAudioCatalog?.();
  } else if (tab === "jobs") {
    handlers.refreshJobsAndLogs?.();
  }
}

export function hydrateFromData(ov, al) {
  state.overview = ov;
  state.assets = (al && al.assets) || [];
  state.cacheBust = Date.now();
  handlers.renderOverview?.();
  handlers.renderAssetsTable?.();
  handlers.renderGallery?.();
  handlers.renderWorkbenchList?.();
  handlers.populateTemplateDropdown?.();
  handlers.renderDyeSwatches?.();
  handlers.checkRunningBatch?.((ov && ov.recent_jobs) || []);
}

export async function refreshAll() {
  try {
    const [ov, al] = await Promise.all([api("/api/overview"), api("/api/assets")]);
    hydrateFromData(ov, al);
  } catch (e) {
    toast("加载控制台数据失败: " + e.message, true);
  }
}

export function openWorkbenchAsset(id) {
  switchTab("workbench");
  return handlers.loadWorkbenchAsset?.(id);
}

export function openCloneModal(id) {
  return handlers.openCloneModal?.(id);
}

export function triggerBuildSingleAsset(id, inlineYaml = null) {
  return handlers.buildSingleAsset?.(id, inlineYaml);
}

export function bindNavigationEvents() {
  document.querySelectorAll(".nav-item").forEach((b) =>
    b.addEventListener("click", () => switchTab(b.dataset.tab))
  );
  document.querySelectorAll("[data-jump]").forEach((b) =>
    b.addEventListener("click", () => switchTab(b.dataset.jump))
  );

  // Global Ctrl+Z / Ctrl+Y / Ctrl+S shortcuts for Workbench & Map Editor
  window.addEventListener("keydown", (e) => {
    if (
      document.activeElement &&
      (document.activeElement.tagName === "TEXTAREA" ||
        document.activeElement.tagName === "INPUT")
    ) {
      return;
    }
    if (state.activeTab === "workbench") {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "z") {
        e.preventDefault();
        handlers.performWbUndo?.();
      } else if (
        (e.ctrlKey || e.metaKey) &&
        (e.key.toLowerCase() === "y" || (e.shiftKey && e.key.toLowerCase() === "z"))
      ) {
        e.preventDefault();
        handlers.performWbRedo?.();
      }
    } else if (state.activeTab === "map") {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "z") {
        e.preventDefault();
        $("mapBtnUndo")?.click();
      } else if (
        (e.ctrlKey || e.metaKey) &&
        (e.key.toLowerCase() === "y" || (e.shiftKey && e.key.toLowerCase() === "z"))
      ) {
        e.preventDefault();
        $("mapBtnRedo")?.click();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        handlers.saveActiveMap?.();
      }
    }
  });
}
