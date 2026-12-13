/**
 * 3D Workbench Extra Parts Drawer: procedural primitive attachment,
 * bone selector, and list of custom added parts.
 */

import { BONE_LABELS, state, $, toast, api, escapeHtml } from "../state.js";

export function renderExtraPartsList() {
  const bones = state.wbIr?.bone_order || ["root"];
  const sel = $("exBone");
  const prev = sel.value;
  sel.innerHTML = bones.map((b) => `<option value="${b}">${BONE_LABELS[b] || b}</option>`).join("");
  if (bones.includes(prev)) sel.value = prev;
  else if (bones.includes("torso")) sel.value = "torso";

  const extras = state.wbBp?.extra_parts || [];
  $("edExtraList").innerHTML = extras.length
    ? extras
        .map(
          (ex) => `<div class="ed-list-item" style="cursor:default;">
            <span><strong>${escapeHtml(ex.name)}</strong> <span class="muted">(${ex.primitive} · ${ex.bone})</span></span>
            <div style="display:flex;gap:4px;">
              <button class="btn small secondary" data-ex-edit="${escapeHtml(ex.name)}">微调</button>
              <button class="btn small danger" data-ex-del="${escapeHtml(ex.name)}">删</button>
            </div>
          </div>`
        )
        .join("")
    : `<div class="muted" style="padding:6px;">暂无追加积木 — 在上方选择形状并点击添加</div>`;
}

export function bindExtraPartsEvents(ctx) {
  $("btnAddExtraPart").addEventListener("click", async () => {
    const name = ($("exName").value || "custom_part").trim().replace(/[^a-zA-Z0-9_-]/g, "_");
    const primitive = $("exPrim").value;
    const bone = $("exBone").value || "root";
    const color = $("exColor").value;
    const glow = $("exGlow").checked;
    const spec = {
      name,
      bone,
      primitive,
      pos: [0.0, 0.24, -0.14],
      color,
      material: glow
        ? { shader: "vfx", emissive: 0.85, unlit: true, outline: false }
        : { shader: "jade", metallic: 0.25, roughness: 0.25 },
    };
    try {
      if (primitive === "lathe") {
        spec.params = {
          profile: state.lathePts.map(([r, y]) => [Number(r.toFixed(3)), Number(y.toFixed(3))]),
        };
      }
      const res = await api("/api/mutate", {
        method: "POST",
        body: JSON.stringify({ yaml: $("wbYamlEditor").value, action: "add_extra_part", spec }),
      });
      $("wbYamlEditor").value = res.yaml;
      ctx.pushUndoSnapshot(res.yaml);
      state.wbBp = res.blueprint;
      ctx.applyCompiledIR(res.ir, false);
      ctx.setEditorMode("part");
      ctx.selectEditTarget(name);
      toast(`✓ 已添加 3D 积木 '${name}'，可直接用滑块调整位置和大小！`);
    } catch (e) {
      toast("添加失败: " + e.message, true);
    }
  });

  $("edExtraList").addEventListener("click", async (e) => {
    const editBtn = e.target.closest("[data-ex-edit]");
    if (editBtn) {
      ctx.setEditorMode("part");
      ctx.selectEditTarget(editBtn.dataset.exEdit);
      return;
    }
    const delBtn = e.target.closest("[data-ex-del]");
    if (delBtn) {
      try {
        const res = await api("/api/mutate", {
          method: "POST",
          body: JSON.stringify({
            yaml: $("wbYamlEditor").value,
            action: "remove_extra_part",
            name: delBtn.dataset.exDel,
          }),
        });
        $("wbYamlEditor").value = res.yaml;
        state.wbBp = res.blueprint;
        ctx.applyCompiledIR(res.ir, false);
        renderExtraPartsList();
        toast(`已移除自定义积木 ${delBtn.dataset.exDel}`);
      } catch (err) {
        toast("移除失败: " + err.message, true);
      }
    }
  });
}
