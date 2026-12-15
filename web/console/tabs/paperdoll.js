/**
 * XianForge 2.0 Studio — Interactive Plain-Robe + 6-Slot Mix-and-Match Dressing Room Tab.
 * Supports 52 Guofeng sets (312 appearances) locked to 剑/枪/珠/折扇 weapon types.
 */

import { createXianWebGLEngine } from "../../webgl_engine.js";
import { $, toast, api, escapeHtml } from "../state.js";

const WEAPON_TABS = [
  { id: "all", label: "全部" },
  { id: "sword", label: "剑" },
  { id: "spear", label: "枪" },
  { id: "orb", label: "珠" },
  { id: "fan", label: "折扇" },
];

const pdState = {
  inited: false,
  catalog: null,
  engine: null,
  heroId: "hero_jianxiake",
  grade: "Yi",
  burnActive: false,
  anim: "idle",
  yawDeg: 16,
  weaponFilter: "all",
  styleQuery: "",
  selectedStyle: "",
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

function applyStyleSet(styleTag) {
  pdState.selectedStyle = styleTag === "plain" ? "" : styleTag;
  for (const k of Object.keys(pdState.slots)) pdState.slots[k] = "";
  if (styleTag && styleTag !== "plain" && pdState.catalog) {
    for (const a of pdState.catalog.appearances) {
      if (a.style_tag === styleTag) pdState.slots[a.slot] = a.id;
    }
  }
  renderSelectors();
  composeAndLoad();
}

function filteredStyles() {
  const styles = pdState.catalog?.styles || [];
  const q = pdState.styleQuery.trim().toLowerCase();
  return styles.filter((s) => {
    if (pdState.weaponFilter !== "all" && s.weapon_type !== pdState.weaponFilter) return false;
    if (!q) return true;
    return (
      String(s.name || "").toLowerCase().includes(q) ||
      String(s.id || "").toLowerCase().includes(q) ||
      String(s.weapon_zh || "").toLowerCase().includes(q)
    );
  });
}

function renderSelectors() {
  if (!pdState.catalog) return;
  const { heroes, styles, tiers, slots, appearances } = pdState.catalog;
  const matchedStyles = filteredStyles();

  $("pdHeroBtns").innerHTML = heroes
    .map(
      (h) =>
        `<button class="btn ${pdState.heroId === h.id ? "primary" : "secondary"} btn-sm" data-pd-hero="${escapeHtml(h.id)}">${escapeHtml(h.name)}</button>`
    )
    .join("");

  const wtChips = WEAPON_TABS.map((wt) => {
    const cnt = wt.id === "all" ? styles.length : styles.filter((s) => s.weapon_type === wt.id).length;
    return `<button class="btn ${pdState.weaponFilter === wt.id ? "primary" : "secondary"} btn-sm" data-pd-wt="${wt.id}">${wt.label}(${cnt})</button>`;
  }).join("");

  const styleOpts = matchedStyles
    .map(
      (s) =>
        `<option value="${escapeHtml(s.id)}" ${pdState.selectedStyle === s.id ? "selected" : ""}>[${escapeHtml(s.weapon_zh || "")}] ${escapeHtml(s.name)}（${escapeHtml(s.id)}）</option>`
    )
    .join("");

  $("pdStylePresets").innerHTML = `<div style="display:flex;flex-direction:column;gap:6px;width:100%;">
    <div style="display:flex;flex-wrap:wrap;gap:4px;">
      <button class="btn secondary btn-sm" data-pd-preset="plain">素白中衣</button>
      ${wtChips}
    </div>
    <div style="display:flex;gap:4px;">
      <input id="pdStyleSearch" class="input" type="text" placeholder="搜索 ${styles.length} 套套装（名称/武器）..." value="${escapeHtml(pdState.styleQuery)}" style="flex:1;padding:4px 6px;font-size:12px;" />
    </div>
    <select id="pdStyleSelect" class="input" style="width:100%;padding:4px 6px;font-size:12px;">
      <option value="">— 一键穿戴整套外观（匹配 ${matchedStyles.length}/${styles.length} 套）—</option>
      ${styleOpts}
    </select>
  </div>`;

  $("pdTierBtns").innerHTML = tiers
    .map(
      (t) =>
        `<button class="btn ${pdState.grade === t.code ? "primary" : "secondary"} btn-sm" style="border-color:${escapeHtml(t.seal_hex)};" data-pd-tier="${escapeHtml(t.code)}">${escapeHtml(t.label)}</button>`
    )
    .join("");

  $("pdSlotPickers").innerHTML = slots
    .map((sl) => {
      const opts = appearances
        .filter((a) => {
          if (a.slot !== sl.id) return false;
          if (sl.id === "weapon" && pdState.weaponFilter !== "all" && a.weapon_type !== pdState.weaponFilter) return false;
          return true;
        })
        .map((a) => {
          const wtPrefix = a.weapon_zh ? `[${a.weapon_zh}] ` : "";
          const setLabel = a.set_name || a.style_tag;
          return `<option value="${escapeHtml(a.id)}" ${pdState.slots[sl.id] === a.id ? "selected" : ""}>${escapeHtml(wtPrefix)}${escapeHtml(a.name)}（${escapeHtml(setLabel)}）</option>`;
        })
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
    btn.onclick = () => applyStyleSet(btn.dataset.pdPreset);
  });
  $("pdStylePresets").querySelectorAll("[data-pd-wt]").forEach((btn) => {
    btn.onclick = () => {
      pdState.weaponFilter = btn.dataset.pdWt;
      renderSelectors();
    };
  });
  const searchEl = $("pdStyleSearch");
  if (searchEl) {
    searchEl.oninput = (ev) => {
      pdState.styleQuery = ev.target.value;
      renderSelectors();
      const el = $("pdStyleSearch");
      if (el) {
        el.focus();
        el.setSelectionRange(el.value.length, el.value.length);
      }
    };
  }
  const styleSel = $("pdStyleSelect");
  if (styleSel) {
    styleSel.onchange = () => {
      if (styleSel.value) applyStyleSet(styleSel.value);
    };
  }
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
      pdState.selectedStyle = "";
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
    $("pdOverlayStats").textContent = `底模: ${pdState.heroId} | 已穿 ${res.equipped_count}/6 件 | 部件 ${st.parts ?? "-"} | 骨骼 ${st.bones ?? 32} | 三角面 ${st.triangles ?? "-"}`;
    const activeNames = pieces.map((p) => {
      const app = pdState.catalog?.appearances?.find((a) => a.id === p.appearance_id);
      const wt = app?.weapon_zh ? `·${app.weapon_zh}` : "";
      return `• [${p.slot}${wt}] ${app ? app.name : p.appearance_id}（${p.grade}${p.burn_active ? " · 燃烧+10%" : ""}）`;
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
      toast("加载装备外观目录失败: " + e.message, true);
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
      pdState.burnActive = false;
      const burnEl = $("pdBurnToggle");
      if (burnEl) burnEl.checked = false;
      applyStyleSet("plain");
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
