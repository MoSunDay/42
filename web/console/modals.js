/**
 * Shared studio modal dialogs: New Asset Wizard, Clone/Dye Fork Modal,
 * External .obj/.glb Mesh Importer, and generic modal close handlers.
 */

import { state, $, toast, api } from "./state.js";
import { refreshAll, openWorkbenchAsset } from "./router.js";

export function populateTemplateDropdown() {
  const opts = (state.overview && state.overview.options) || {};
  const cat = $("newCat").value;
  const map = {
    character: opts.hair_styles || ["high_ponytail", "twin_buns", "dragon_crown"],
    npc: opts.hair_styles || ["taoist_bun", "merchant_cap", "warrior_knot"],
    creature: opts.creature_archetypes || ["paopao", "linghu", "turtle", "dragon_baby", "golem"],
    item: opts.item_types || ["gourd", "sword", "chest", "ingot", "crystal", "pendant", "donghuang_bell"],
    scene: opts.scene_types || ["pavilion", "peach_tree", "lantern_post", "portal", "stall", "tile_ground"],
    vfx: opts.vfx_types || ["fire_lotus", "sword_rain", "heal_aura", "seal_talisman", "lightning_strike"],
  };
  $("newTemplate").innerHTML = (map[cat] || [])
    .map((v) => `<option value="${v}">${v}</option>`)
    .join("");
}

export function openCloneAssetModal(id) {
  const a = state.assets.find((x) => x.id === id);
  state.cloneSrcId = id;
  $("cloneSourceLabel").textContent = `源蓝图: ${a ? a.name : id} (${id})`;
  $("cloneId").value = `${id}_var`;
  $("cloneName").value = a ? `${a.name}·新配色` : `${id}_var`;
  $("modalClone").classList.remove("hidden");
}

export function bindModalEvents() {
  document.querySelectorAll("[data-close]").forEach((b) =>
    b.addEventListener("click", () => $(b.dataset.close).classList.add("hidden"))
  );

  // New Asset Wizard
  const openNew = () => {
    populateTemplateDropdown();
    $("newId").value = "";
    $("newName").value = "";
    $("modalNew").classList.remove("hidden");
  };
  $("btnNewAssetTop").addEventListener("click", openNew);
  $("btnNewAssetList").addEventListener("click", openNew);
  $("newCat").addEventListener("change", populateTemplateDropdown);

  $("btnConfirmNew").addEventListener("click", async () => {
    const id = $("newId").value.trim();
    const name = $("newName").value.trim() || id;
    if (!id) return toast("请输入合法的资产 ID（字母/数字/下划线）", true);
    try {
      const res = await api("/api/asset", {
        method: "POST",
        body: JSON.stringify({
          id,
          name,
          category: $("newCat").value,
          template: $("newTemplate").value,
          dye: $("newDye").value,
          build_now: $("newBuildNow").checked,
        }),
      });
      $("modalNew").classList.add("hidden");
      toast(`✓ 已创建资产 ${res.id}`);
      await refreshAll();
      await openWorkbenchAsset(res.id);
    } catch (e) {
      toast("创建失败: " + e.message, true);
    }
  });

  // Clone / Dye Fork Modal
  $("btnConfirmClone").addEventListener("click", async () => {
    const id = $("cloneId").value.trim();
    if (!id || !state.cloneSrcId) return;
    try {
      await api(`/api/clone/${encodeURIComponent(state.cloneSrcId)}`, {
        method: "POST",
        body: JSON.stringify({
          id,
          name: $("cloneName").value.trim(),
          dye: $("cloneDye").value,
          build_now: true,
        }),
      });
      $("modalClone").classList.add("hidden");
      toast(`✓ 已派生并构建 ${id}`);
      await refreshAll();
    } catch (e) {
      toast("派生失败: " + e.message, true);
    }
  });

  // External .obj / .glb Mesh Importer Modal
  $("btnImportMeshTop")?.addEventListener("click", () =>
    $("modalImportMesh").classList.remove("hidden")
  );
  $("impFile")?.addEventListener("change", () => {
    const f = $("impFile").files?.[0];
    if (f && !$("impId").value.trim()) {
      const stem = f.name
        .replace(/\.[^.]+$/, "")
        .replace(/[^a-zA-Z0-9_-]/g, "_")
        .toLowerCase();
      $("impId").value = `ext_${stem}`;
      if (!$("impName").value.trim()) $("impName").value = stem;
    }
  });
  $("btnConfirmImportMesh")?.addEventListener("click", async () => {
    const f = $("impFile").files?.[0];
    const id = $("impId").value.trim();
    if (!f || !id) {
      toast("请选择 .obj 或 .glb 文件并填写资产 ID", true);
      return;
    }
    try {
      const arrBuf = await f.arrayBuffer();
      const bytes = new Uint8Array(arrBuf);
      let bin = "";
      for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
      const data_base64 = btoa(bin);
      toast(`📥 正在上传并国风化编译 ${f.name}...`);
      const res = await api("/api/import-mesh", {
        method: "POST",
        body: JSON.stringify({
          filename: f.name,
          data_base64,
          id,
          name: $("impName").value.trim() || id,
          shader: $("impShader").value,
          color: $("impColor").value,
          target_height: Number($("impHeight").value) || 1.25,
          build_now: $("impBuildNow").checked,
        }),
      });
      $("modalImportMesh").classList.add("hidden");
      toast(`✓ 成功导入外部 3D 模型 '${res.id}'`);
      await refreshAll();
      openWorkbenchAsset(res.id);
    } catch (e) {
      toast("导入 3D 模型失败: " + e.message, true);
    }
  });
}
