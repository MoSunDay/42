/**
 * Visual Authoring tools inside Workbench: 2D Lathe Profile Curve Editor
 * and Character Maker (face, outfit, weapon, palette, and proportions).
 */

import { state, $, toast, api } from "../state.js";

const LATHE_PRESETS = {
  vase: [[0.06, 0.0], [0.11, 0.06], [0.12, 0.14], [0.05, 0.22], [0.08, 0.29], [0.05, 0.32]],
  gourd: [[0.04, 0.0], [0.12, 0.07], [0.11, 0.13], [0.045, 0.17], [0.085, 0.23], [0.05, 0.29], [0.025, 0.33]],
  bell: [[0.14, 0.0], [0.12, 0.05], [0.10, 0.16], [0.09, 0.25], [0.05, 0.29], [0.02, 0.33]],
  crown: [[0.08, 0.0], [0.10, 0.06], [0.12, 0.14], [0.09, 0.20], [0.06, 0.26], [0.02, 0.30]],
};

let stageCtx = {
  pushUndoSnapshot: () => {},
  applyCompiledIR: () => {},
};

export function drawLatheCanvas() {
  const c = $("latheCanvas");
  if (!c) return;
  const ctx = c.getContext("2d");
  const w = c.width;
  const h = c.height;
  const cx = w * 0.5;
  ctx.clearRect(0, 0, w, h);

  ctx.strokeStyle = "rgba(255,255,255,0.10)";
  ctx.lineWidth = 1;
  for (let gy = 20; gy < h; gy += 30) {
    ctx.beginPath();
    ctx.moveTo(0, gy);
    ctx.lineTo(w, gy);
    ctx.stroke();
  }
  ctx.strokeStyle = "rgba(216,169,84,0.45)";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(cx, 8);
  ctx.lineTo(cx, h - 8);
  ctx.stroke();
  ctx.setLineDash([]);

  const toXY = (r, y) => [cx + (r / 0.18) * (w * 0.42), h - 14 - (y / 0.36) * (h - 28)];
  const toXYMir = (r, y) => [cx - (r / 0.18) * (w * 0.42), h - 14 - (y / 0.36) * (h - 28)];

  const pts = state.lathePts;
  if (pts.length >= 2) {
    ctx.fillStyle = "rgba(216, 169, 84, 0.16)";
    ctx.beginPath();
    pts.forEach(([r, y], i) => {
      const [px, py] = toXY(r, y);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    });
    for (let i = pts.length - 1; i >= 0; i--) {
      const [px, py] = toXYMir(pts[i][0], pts[i][1]);
      ctx.lineTo(px, py);
    }
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = "#eab308";
    ctx.lineWidth = 2;
    ctx.beginPath();
    pts.forEach(([r, y], i) => {
      const [px, py] = toXY(r, y);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    });
    ctx.stroke();

    ctx.strokeStyle = "rgba(56, 189, 248, 0.55)";
    ctx.beginPath();
    pts.forEach(([r, y], i) => {
      const [px, py] = toXYMir(r, y);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    });
    ctx.stroke();
  }

  pts.forEach(([r, y]) => {
    const [px, py] = toXY(r, y);
    ctx.fillStyle = "#fde68a";
    ctx.beginPath();
    ctx.arc(px, py, 5, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#0b0f1a";
    ctx.lineWidth = 1.5;
    ctx.stroke();
  });
}

function populateMakerDropdowns() {
  const opts = (state.overview && state.overview.options) || {};
  const fill = (id, list) => {
    const el = $(id);
    if (!el || !list) return;
    el.innerHTML = list.map((v) => `<option value="${v}">${v}</option>`).join("");
  };
  fill("mkHair", opts.hair_styles || ["high_ponytail", "twin_buns", "dragon_crown", "taoist_bun", "merchant_cap", "warrior_knot"]);
  fill("mkEye", opts.eye_styles || ["heroic", "cute", "wise"]);
  fill("mkBrow", opts.brow_styles || ["heroic", "gentle", "stern", "elder"]);
  fill("mkMouth", opts.mouth_styles || ["smile", "determined", "calm", "hidden"]);
  fill("mkBeard", opts.beards || ["none", "long_beard", "short_beard", "mustache"]);
  fill("mkOutfit", opts.outfit_styles || ["warrior", "robe", "fairy", "dragon", "elder", "merchant", "apron"]);
  fill("mkBack", opts.back_accessories || ["ribbons", "cape", "halo", "sword_sheath", "none"]);
  fill("mkWeapon", opts.weapons || ["sword", "spear", "fan", "staff", "saber", "chakram", "bow", "hammer", "whisk", "none"]);
}

export function syncCharacterMakerFromBlueprint() {
  populateMakerDropdowns();
  const bp = state.wbBp || {};
  const isHumanoid = bp.category === "character" || bp.category === "npc";
  if ($("mkHint")) {
    $("mkHint").textContent = isHumanoid
      ? `正在可视化捏脸/换装: ${bp.name || bp.id}（无需手写 YAML，点击应用即刻重绘 3D 骨架）`
      : `当前资产类别为 '${bp.category || "--"}'（捏脸换装仅对 character / npc 生效）`;
  }
  const app = bp.appearance || {};
  const out = bp.outfit || {};
  const wpn = bp.weapon || {};
  const pal = bp.palette || {};
  const pr = bp.proportions || {};
  const setSel = (id, v) => {
    if ($(id) && v != null) $(id).value = v;
  };
  setSel("mkHair", app.hair_style || "high_ponytail");
  setSel("mkEye", app.eye_style || "heroic");
  setSel("mkBrow", app.brow_style || "heroic");
  setSel("mkMouth", app.mouth_style || "smile");
  setSel("mkBeard", app.beard || "none");
  setSel("mkOutfit", out.style || "warrior");
  setSel("mkBack", out.back_accessory || "none");
  setSel("mkWeapon", wpn.type || "sword");
  if ($("mkPauldrons")) $("mkPauldrons").checked = Boolean(out.pauldrons);
  if ($("mkSleeves")) $("mkSleeves").checked = Boolean(out.wide_sleeves);
  const setCol = (id, v) => {
    if ($(id) && /^#[0-9a-fA-F]{6}$/.test(v || "")) $(id).value = v;
  };
  setCol("mkColSkin", pal.skin);
  setCol("mkColHair", pal.hair);
  setCol("mkColEye", pal.eye);
  setCol("mkColPrimary", pal.primary);
  setCol("mkColAccent", pal.accent);
  const setPr = (sl, vl, v) => {
    const n = Number(v ?? 1.0);
    if ($(sl)) $(sl).value = n.toFixed(2);
    if ($(vl)) $(vl).textContent = n.toFixed(2);
  };
  setPr("mkPropHead", "mkValHead", pr.head_scale);
  setPr("mkPropTorso", "mkValTorso", pr.torso_height);
  setPr("mkPropShoulder", "mkValShoulder", pr.shoulder_width);
  setPr("mkPropWaist", "mkValWaist", pr.waist_width);
  setPr("mkPropLeg", "mkValLeg", pr.leg_length);
}

export async function applyCharacterMaker() {
  const fields = {
    "appearance.hair_style": $("mkHair").value,
    "appearance.eye_style": $("mkEye").value,
    "appearance.brow_style": $("mkBrow").value,
    "appearance.mouth_style": $("mkMouth").value,
    "appearance.beard": $("mkBeard").value,
    "outfit.style": $("mkOutfit").value,
    "outfit.pauldrons": $("mkPauldrons").checked,
    "outfit.wide_sleeves": $("mkSleeves").checked,
    "outfit.back_accessory": $("mkBack").value,
    "weapon.type": $("mkWeapon").value,
    "palette.skin": $("mkColSkin").value,
    "palette.hair": $("mkColHair").value,
    "palette.eye": $("mkColEye").value,
    "palette.primary": $("mkColPrimary").value,
    "palette.accent": $("mkColAccent").value,
    "proportions.head_scale": Number($("mkPropHead").value),
    "proportions.torso_height": Number($("mkPropTorso").value),
    "proportions.shoulder_width": Number($("mkPropShoulder").value),
    "proportions.waist_width": Number($("mkPropWaist").value),
    "proportions.leg_length": Number($("mkPropLeg").value),
  };
  try {
    const res = await api("/api/mutate", {
      method: "POST",
      body: JSON.stringify({ yaml: $("wbYamlEditor").value, action: "set_fields", fields }),
    });
    $("wbYamlEditor").value = res.yaml;
    state.wbBp = res.blueprint;
    stageCtx.pushUndoSnapshot(res.yaml);
    stageCtx.applyCompiledIR(res.ir, false);
    $("wbStatus").textContent = "✓ 捏脸/换装参数已应用到 3D 骨架（点击「💾 保存」持久化）";
    toast("✓ 捏脸/换装已实时更新");
  } catch (e) {
    toast("应用捏脸参数失败: " + e.message, true);
  }
}

export function bindWorkbenchMakerEvents(ctx) {
  stageCtx = { ...stageCtx, ...ctx };

  $("exPrim")?.addEventListener("change", () => {
    const isLathe = $("exPrim").value === "lathe";
    $("latheEditorBox")?.classList.toggle("hidden", !isLathe);
    if (isLathe) drawLatheCanvas();
  });

  document.querySelectorAll("[data-lathe-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = LATHE_PRESETS[btn.dataset.lathePreset];
      if (p) {
        state.lathePts = p.map((pt) => [...pt]);
        drawLatheCanvas();
      }
    });
  });

  const lc = $("latheCanvas");
  if (lc) {
    let dragIdx = -1;
    const mapMouse = (e) => {
      const rect = lc.getBoundingClientRect();
      const x = ((e.clientX - rect.left) / rect.width) * lc.width;
      const y = ((e.clientY - rect.top) / rect.height) * lc.height;
      return [x, y];
    };
    const toRY = (x, y) => {
      const cx = lc.width * 0.5;
      const r = Math.max(0.015, Math.min(0.17, (Math.abs(x - cx) / (lc.width * 0.42)) * 0.18));
      const py = Math.max(0.0, Math.min(0.35, ((lc.height - 14 - y) / (lc.height - 28)) * 0.36));
      return [r, py];
    };
    lc.addEventListener("pointerdown", (e) => {
      const [mx, my] = mapMouse(e);
      const cx = lc.width * 0.5;
      let best = -1;
      let bestD = 14;
      state.lathePts.forEach(([r, y], i) => {
        const px = cx + (r / 0.18) * (lc.width * 0.42);
        const py = lc.height - 14 - (y / 0.36) * (lc.height - 28);
        const d = Math.hypot(mx - px, my - py);
        if (d < bestD) {
          bestD = d;
          best = i;
        }
      });
      dragIdx = best;
      if (dragIdx >= 0) lc.setPointerCapture(e.pointerId);
    });
    lc.addEventListener("pointermove", (e) => {
      if (dragIdx < 0) return;
      const [mx, my] = mapMouse(e);
      state.lathePts[dragIdx] = toRY(mx, my);
      drawLatheCanvas();
    });
    lc.addEventListener("pointerup", () => {
      dragIdx = -1;
    });
    lc.addEventListener("dblclick", (e) => {
      const [mx, my] = mapMouse(e);
      state.lathePts.push(toRY(mx, my));
      state.lathePts.sort((a, b) => a[1] - b[1]);
      drawLatheCanvas();
    });
  }

  [
    ["mkPropHead", "mkValHead"],
    ["mkPropTorso", "mkValTorso"],
    ["mkPropShoulder", "mkValShoulder"],
    ["mkPropWaist", "mkValWaist"],
    ["mkPropLeg", "mkValLeg"],
  ].forEach(([sl, vl]) => {
    $(sl)?.addEventListener("input", () => {
      $(vl).textContent = Number($(sl).value).toFixed(2);
    });
  });
  $("btnApplyMaker")?.addEventListener("click", applyCharacterMaker);
}
