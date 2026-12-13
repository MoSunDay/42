/**
 * XianForge 2.0 Studio — Interactive Plain-Robe + 6-Slot Mix-and-Match Dressing Room Tab.
 * Composes live 3D WebGL2 models via `POST /api/paperdoll/compose` and renders 2x SSAA
 * Guofeng snapshots via `POST /api/paperdoll/render`.
 */

import { createXianWebGLEngine } from "../../webgl_engine.js";
import { $, toast, api, escapeHtml } from "../state.js";

const pdState = {
  inited: false,
  catalog: null,
  engine: null,
  heroId: "hero_jianxiake",
  grade: "Yi",
  burnActive: false,
  anim: "idle",
  yawDeg: 16,
  slots: {
    armor: "",
    helmet: "",
    weapon: "",
    belt: "",
    boots: "",
    necklace: "",
  },
};

function buildPiecesPayload() {
  const pieces = [];
  for (const [slot, appId] of Object.entries(pdState.slots)) {
    if (appId) {
      pieces.push({
        slot,
        appearance_id: appId,
        grade: pdState.grade,
        burn_active: pdState.burnActive,
      });
    }
  }
  return pieces;
}

function renderSelectors() {
  if (!pdState.catalog) return;
  const { heroes, styles, tiers, slots, appearances } = pdState.catalog;

  $("pdHeroBtns").innerHTML = heroes
    .map(
      (h) =>
        `<button class="btn ${pdState.heroId === h.id ? "primary" : "secondary"} btn-sm" data-pd-hero="${escapeHtml(h.id)}">${escapeHtml(h.name)}</button>`
    )
    .join("");

  $("pdStylePresets").innerHTML = [
    `<button class="btn secondary btn-sm" data-pd-preset="plain">素白中衣</button>`,
    ...styles.map(
      (s) =>
        `<button class="btn secondary btn-sm" data-pd-preset="${escapeHtml(s.id)}">${escapeHtml(s.name)}</button>`
    ),
  ].join("");

  $("pdTierBtns").innerHTML = tiers
    .map(
      (t) =>
        `<button class="btn ${pdState.grade === t.code ? "primary" : "secondary"} btn-sm" style="border-color:${escapeHtml(t.seal_hex)};" data-pd-tier="${escapeHtml(t.code)}">${escapeHtml(t.label)}</button>`
    )
    .join("");

  $("pdSlotPickers").innerHTML = slots
    .map((sl) => {
      const opts = appearances
        .filter((a) => a.slot === sl.id)
        .map(
          (a) =>
            `<option value="${escapeHtml(a.id)}" ${pdState.slots[sl.id] === a.id ? "selected" : ""}>${escapeHtml(a.name)}（${escapeHtml(a.style_tag)}）</option>`
        )
        .join("");
      return `<div style="display:flex;align-items:center;justify-content:space-between;gap:6px;">
        <span style="font-size:12px;width:82px;opacity:.9;">${escapeHtml(sl.name)}</span>
        <select class="input" data-pd-slot="${escapeHtml(sl.id)}" style="flex:1;padding:4px 6px;font-size:12px;">
          <option value="" ${!pdState.slots[sl.id] ? "selected" : ""}>— 无（显露素白中衣）—</option>
          ${opts}
        </select>
      </div>`;
    })
    .join("");

  $("pdHeroBtns").querySelectorAll("[data-pd-hero]").forEach((btn) => {
    btn.onclick = () => {
      pdState.heroId = btn.dataset.pdHero;
      renderSelectors();
      composeAndLoad();
    };
  });
  $("pdStylePresets").querySelectorAll("[data-pd-preset]").forEach((btn) => {
    btn.onclick = () => {
      const style = btn.dataset.pdPreset;
      for (const k of Object.keys(pdState.slots)) pdState.slots[k] = "";
      if (style !== "plain") {
        for (const a of pdState.catalog.appearances) {
          if (a.style_tag === style) pdState.slots[a.slot] = a.id;
        }
      }
      renderSelectors();
      composeAndLoad();
    };
  });
  $("pdTierBtns").querySelectorAll("[data-pd-tier]").forEach((btn) => {
    btn.onclick = () => {
      pdState.grade = btn.dataset.pdTier;
      renderSelectors();
      composeAndLoad();
    };
  });
  $("pdSlotPickers").querySelectorAll("[data-pd-slot]").forEach((sel) => {
    sel.onchange = () => {
      pdState.slots[sel.dataset.pdSlot] = sel.value;
      composeAndLoad();
    };
  });
}

async function composeAndLoad() {
  try {
    const pieces = buildPiecesPayload();
    const res = await api("/api/paperdoll/compose", {
      method: "POST",
      body: JSON.stringify({ hero_id: pdState.heroId, pieces }),
    });
    if (!pdState.engine) {
      pdState.engine = createXianWebGLEngine($("pdWebglCanvas"));
    }
    pdState.engine.loadIR(res.ir);
    if (typeof pdState.engine.setAnim === "function") {
      pdState.engine.setAnim(pdState.anim);
    }
    $("pdCacheKey").textContent = res.cache_key || pdState.heroId;
    const st = res.stats || {};
    $("pdOverlayStats").textContent = `底模: ${pdState.heroId} | 已穿 ${res.equipped_count}/6 件 | 部件 ${st.parts ?? "-"} | 骨骼 ${st.bones ?? 23} | 三角面 ${st.triangles ?? "-"}`;
    const activeNames = pieces.map((p) => {
      const app = pdState.catalog?.appearances?.find((a) => a.id === p.appearance_id);
      return `• [${p.slot}] ${app ? app.name : p.appearance_id}（${p.grade}${p.burn_active ? " · 🔥燃烧+10%" : ""}）`;
    });
    $("pdLoadoutSummary").innerHTML = activeNames.length
      ? activeNames.map((line) => `<div>${escapeHtml(line)}</div>`).join("")
      : `<div style="opacity:.75;">当前为「素白中衣」纯净素体（0 外装穿戴）。</div>`;
  } catch (e) {
    toast("试衣台拼装失败: " + e.message, true);
  }
}

async function exportSnapshotPng() {
  try {
    const pieces = buildPiecesPayload();
    const resp = await fetch("/api/paperdoll/render", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        hero_id: pdState.heroId,
        pieces,
        anim: pdState.anim,
        yaw_deg: pdState.yawDeg,
        size: 320,
      }),
    });
    if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    const blob = await resp.blob();
    const url = URL.createObjectURL(blob);
    $("pdSnapshotImg").src = url;
    toast("已生成 2x SSAA 国风实景快照！");
  } catch (e) {
    toast("导出快照失败: " + e.message, true);
  }
}

export async function initPaperdollStudioIfNeeded() {
  if (!pdState.inited) {
    pdState.inited = true;
    try {
      pdState.catalog = await api("/api/paperdoll/catalog");
    } catch (e) {
      toast("加载 36 款外观目录失败: " + e.message, true);
      return;
    }
    renderSelectors();
  }
  await composeAndLoad();
}

export function bindPaperdollStudioEvents() {
  const stripBtn = $("pdBtnStripPlain");
  if (stripBtn) {
    stripBtn.onclick = () => {
      for (const k of Object.keys(pdState.slots)) pdState.slots[k] = "";
      pdState.burnActive = false;
      const burnEl = $("pdBurnToggle");
      if (burnEl) burnEl.checked = false;
      renderSelectors();
      composeAndLoad();
    };
  }
  const burnEl = $("pdBurnToggle");
  if (burnEl) {
    burnEl.onchange = () => {
      pdState.burnActive = Boolean(burnEl.checked);
      composeAndLoad();
    };
  }
  const animSel = $("pdAnimSelect");
  if (animSel) {
    animSel.onchange = () => {
      pdState.anim = animSel.value;
      if (pdState.engine && typeof pdState.engine.setAnim === "function") {
        pdState.engine.setAnim(pdState.anim);
      }
    };
  }
  const flipBtn = $("pdBtnFlipBack");
  if (flipBtn) {
    flipBtn.onclick = () => {
      pdState.yawDeg = (pdState.yawDeg + 180) % 360;
      if (pdState.engine && typeof pdState.engine.setYaw === "function") {
        pdState.engine.setYaw(pdState.yawDeg);
      }
      exportSnapshotPng();
    };
  }
  const pngBtn = $("pdBtnExportPng");
  if (pngBtn) pngBtn.onclick = () => exportSnapshotPng();
}
