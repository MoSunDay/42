/**
 * XianForge 2.0 Studio Console — thin modular entrypoint.
 * Registers cross-module tab handlers, wires DOM events, hydrates SSR boot data,
 * and applies initial deep-link parameters.
 */

import { TAB_TITLES } from "./console/state.js";
import { registerHandlers, switchTab, hydrateFromData, refreshAll, bindNavigationEvents } from "./console/router.js";
import { populateTemplateDropdown, openCloneAssetModal, bindModalEvents } from "./console/modals.js";
import { renderOverview, checkRunningBatch, refreshJobsAndLogs, bindDashboardEvents } from "./console/tabs/dashboard.js";
import { renderAssetsTable, buildSingleAsset, bindAssetsEvents } from "./console/tabs/assets.js";
import { hydrateItemsBoot, initItemWorkshopIfNeeded, bindItemWorkshopEvents } from "./console/tabs/items.js";
import { renderGallery, bindGalleryEvents } from "./console/tabs/gallery.js";
import { appendTerm, bindTerminalEvents } from "./console/tabs/terminal.js";
import { initVfxStudioIfNeeded, bindVfxStudioEvents } from "./console/tabs/vfx.js";
import { initPaperdollStudioIfNeeded, bindPaperdollStudioEvents } from "./console/tabs/paperdoll.js";
import { ensureWorkbenchEngine, renderWorkbenchList, renderDyeSwatches, loadWorkbenchAsset, performWbUndo, performWbRedo } from "./console/workbench/stage.js";
import { bindWorkbenchEvents } from "./console/workbench/controls.js";
import { bindWysiwygViewportEvents } from "./console/wysiwyg_viewport.js";
import { initMapEditorIfNeeded, saveActiveMap, hydrateMapBoot, bindMapEditorEvents } from "./console/map/editor.js";
import { loadAudioCatalog, hydrateAudioBoot, bindAudioEvents } from "./console/audio/studio.js";

async function init() {
  registerHandlers({
    renderOverview,
    checkRunningBatch,
    refreshJobsAndLogs,
    renderAssetsTable,
    buildSingleAsset,
    renderGallery,
    populateTemplateDropdown,
    openCloneModal: openCloneAssetModal,
    ensureWorkbenchEngine,
    renderWorkbenchList,
    renderDyeSwatches,
    loadWorkbenchAsset,
    performWbUndo,
    performWbRedo,
    initVfxStudioIfNeeded,
    initPaperdollStudioIfNeeded,
    initItemWorkshopIfNeeded,
    initMapEditorIfNeeded,
    saveActiveMap,
    loadAudioCatalog,
  });

  bindNavigationEvents();
  bindModalEvents();
  bindDashboardEvents();
  bindAssetsEvents();
  bindGalleryEvents();
  bindTerminalEvents();
  bindWorkbenchEvents();
  bindWysiwygViewportEvents();
  bindMapEditorEvents();
  bindAudioEvents();
  bindVfxStudioEvents();
  bindPaperdollStudioEvents();
  bindItemWorkshopEvents();

  appendTerm("term-ok", "XianForge 2.0 Pure Rust CUI Terminal Ready. Type 'help' to see commands.");

  if (window.__XIANFORGE_BOOT__) {
    hydrateFromData(window.__XIANFORGE_BOOT__.overview, window.__XIANFORGE_BOOT__.assets);
    hydrateItemsBoot(window.__XIANFORGE_BOOT__);
    hydrateAudioBoot(window.__XIANFORGE_BOOT__);
    hydrateMapBoot(window.__XIANFORGE_BOOT__);
  }

  const params = new URLSearchParams(window.location.search);
  const qAsset = params.get("asset");
  const qTab = params.get("tab");
  if (qAsset) {
    switchTab("workbench");
    loadWorkbenchAsset(qAsset);
  } else if (qTab && TAB_TITLES[qTab]) {
    switchTab(qTab);
  }

  if (!window.__XIANFORGE_BOOT__) await refreshAll();
}

init();
