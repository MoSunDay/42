/**
 * XianForge Studio Item Asset Workshop tab (pure-functional, zero `class`).
 * Provides 10-category × sub-category filtering, millisecond search over 210 ItemDefs,
 * live Rust-rendered Tiangan 5-tier frame overlay previews, one-click ItemDefId scaffolding,
 * bidirectional sync check, and manifest JSON export.
 */

import { state, $, toast, api, escapeHtml } from "../state.js";
import { openWorkbenchAsset, refreshAll } from "../router.js";

const GRADE_STYLE = {
  Wu: { label: "戊", color: "#8A94A6" },
  Ding: { label: "丁", color: "#22C55E" },
  Bing: { label: "丙", color: "#3B82F6" },
  Yi: { label: "乙", color: "#A855F7" },
  Jia: { label: "甲", color: "#F59E0B" },
  Dynamic: { label: "五品", color: "#D8A954" },
};

const activeBlobUrls = [];

function clearPreviewBlobs() {
  while (activeBlobUrls.length) {
    URL.revokeObjectURL(activeBlobUrls.pop());
  }
}

export function hydrateItemsBoot(boot) {
  if (boot && boot.items_catalog && boot.items_catalog.ok) {
    state.itemsCatalog = boot.items_catalog;
    updateSidebarWarnBadge();
    renderItemWorkshop();
  }
}

export async function initItemWorkshopIfNeeded(force = false) {
  if (!force && state.itemsCatalog) {
    renderItemWorkshop();
    return;
  }
  try {
    state.itemsCatalog = await api("/api/items/catalog");
    updateSidebarWarnBadge();
    renderItemWorkshop();
  } catch (e) {
    toast("加载物品资产工坊失败: " + e.message, true);
  }
}

function updateSidebarWarnBadge() {
  const badge = $("navItemsWarnBadge");
  if (!badge || !state.itemsCatalog) return;
  const warns = (state.itemsCatalog.summary && state.itemsCatalog.summary.warning_count) || 0;
  badge.textContent = warns > 0 ? String(warns) : "";
  badge.classList.toggle("hidden", warns === 0);
}

function populateScaffoldCategories(taxonomy) {
  const sel = $("iwScafCat");
  if (!sel || sel.options.length > 0) return;
  sel.innerHTML = (taxonomy || [])
    .map((c) => `<option value="${escapeHtml(c.code)}">${escapeHtml(c.label)} (${escapeHtml(c.code)})</option>`)
    .join("");
}

function renderSummary(summary) {
  if (!summary) return;
  $("iwStatItems").textContent = String(summary.total_items || 0);
  $("iwStatBps").textContent = String(summary.total_blueprints || 0);
  $("iwStatCovered").textContent = `${summary.covered_items || 0} / ${summary.total_items || 0}`;
  const w = summary.warning_count || 0;
  $("iwStatWarns").textContent = w === 0 ? "0 ✓" : `${w} 异常`;
  $("iwStatWarns").style.color = w === 0 ? "#4ade80" : "#f87171";
  $("iwWarnCountPill").textContent = String(w);
}

function renderTaxonomyTree(taxonomy) {
  const wrap = $("iwTreeBody");
  if (!wrap) return;
  const activeCat = state.iwCategory || "all";
  const activeSub = state.iwSubCategory || "";

  wrap.innerHTML = (taxonomy || [])
    .map((c) => {
      const catActive = activeCat === c.code && !activeSub;
      const expanded = activeCat === c.code;
      const warn = c.warning_count > 0 ? `<span class="iw-warn-dot">${c.warning_count}</span>` : "";
      const subsHtml = expanded
        ? `<div class="iw-sub-list">${(c.sub_categories || [])
            .map((s) => {
              const sAct = activeCat === c.code && activeSub === s.code;
              return `<button class="iw-sub-node${sAct ? " active" : ""}" data-iw-cat="${escapeHtml(c.code)}" data-iw-sub="${escapeHtml(s.code)}">
                <span>${escapeHtml(s.label)}</span>
                <span class="muted">${s.item_count}</span>
              </button>`;
            })
            .join("")}</div>`
        : "";
      return `<div class="iw-cat-group">
        <button class="iw-cat-node${catActive ? " active" : ""}" data-iw-cat="${escapeHtml(c.code)}" data-iw-sub="">
          <span>${expanded ? "▾" : "▸"} ${escapeHtml(c.label)}</span>
          <span class="iw-node-meta">${warn}<span class="muted">${c.item_count}项 / ${c.blueprint_count}蓝图</span></span>
        </button>
        ${subsHtml}
      </div>`;
    })
    .join("");
}

function filteredItems(items) {
  const q = (($("iwSearch") && $("iwSearch").value) || "").trim().toLowerCase();
  const mode = state.iwFilterMode || "all";
  const cat = state.iwCategory || "all";
  const sub = state.iwSubCategory || "";
  return (items || []).filter((it) => {
    if (cat !== "all" && it.category !== cat) return false;
    if (sub && it.sub_category !== sub) return false;
    if (mode === "tradable" && !it.tradable) return false;
    if (mode === "shared" && (it.shared_binding_count || 0) <= 1) return false;
    if (mode === "warn" && it.blueprint_exists && it.blueprint_synced) return false;
    if (q) {
      const hay = `${it.id} ${it.name} ${it.icon_asset_id} ${it.category_zh} ${it.sub_category_zh}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
}

function renderItemsTable(rows) {
  const catLabel = state.iwCategory === "all" ? "全部 10 大类主字典" : `${state.iwCategory}${state.iwSubCategory ? " / " + state.iwSubCategory : ""}`;
  $("iwListTitle").textContent = catLabel;
  $("iwListCount").textContent = `${rows.length} 条`;

  $("iwTableBody").innerHTML = rows
    .map((it) => {
      const g = GRADE_STYLE[it.fixed_grade] || GRADE_STYLE.Dynamic;
      const sel = state.iwSelectedDefId === it.id ? " iw-row-selected" : "";
      const syncTag = !it.blueprint_exists
        ? `<span class="status-tag status-failed">缺失蓝图</span>`
        : it.blueprint_synced
        ? `<span class="status-tag status-done">已同步</span>`
        : `<span class="status-tag status-running">元数据漂移</span>`;
      const shareBadge = it.shared_binding_count > 1
        ? `<span class="pill gold">1:${it.shared_binding_count}</span>`
        : `<span class="pill">1:1</span>`;
      const gemTag = it.gem_level ? `<span class="pill">L${it.gem_level}</span>` : "";
      return `<tr class="iw-item-row${sel}" data-iw-select="${escapeHtml(it.id)}">
        <td><span class="iw-grade-chip" style="border-color:${g.color};color:${g.color};">${g.label}</span></td>
        <td><strong>${escapeHtml(it.name)}</strong> ${gemTag}<div class="muted">${escapeHtml(it.id)}</div></td>
        <td><span>${escapeHtml(it.category_zh)}</span><div class="muted">${escapeHtml(it.sub_category_zh)}</div></td>
        <td><code>${escapeHtml(it.icon_asset_id)}</code> ${shareBadge}</td>
        <td>${syncTag}</td>
        <td style="text-align:right;">
          <button class="btn small secondary" data-iw-wb="${escapeHtml(it.icon_asset_id)}">3D台</button>
        </td>
      </tr>`;
    })
    .join("");
}

export function renderItemWorkshop() {
  const cat = state.itemsCatalog;
  if (!cat) return;
  renderSummary(cat.summary);
  renderTaxonomyTree(cat.taxonomy);
  populateScaffoldCategories(cat.taxonomy);
  const rows = filteredItems(cat.items);
  renderItemsTable(rows);
  if (!state.iwSelectedDefId && rows.length > 0) {
    selectWorkshopItem(rows[0].id);
  }
}

async function renderFiveTierPreview(item) {
  const grid = $("iwGradeGrid");
  if (!grid || !item) return;
  const burn = Boolean($("iwOptBurn") && $("iwOptBurn").checked);
  const bound = Boolean($("iwOptBound") && $("iwOptBound").checked);
  const grades = (state.itemsCatalog && state.itemsCatalog.grades) || [
    { code: "Wu", label: "戊品", color: "#8A94A6" },
    { code: "Ding", label: "丁品", color: "#22C55E" },
    { code: "Bing", label: "丙品", color: "#3B82F6" },
    { code: "Yi", label: "乙品", color: "#A855F7" },
    { code: "Jia", label: "甲品", color: "#F59E0B" },
  ];
  const reqToken = (state.iwPreviewSeq = (state.iwPreviewSeq || 0) + 1);
  grid.innerHTML = grades
    .map(
      (g) => `<div class="iw-grade-card" style="border-color:${g.color};">
        <div class="iw-grade-img-box muted">渲染中...</div>
        <div class="iw-grade-cap" style="color:${g.color};">${escapeHtml(g.label)}</div>
      </div>`
    )
    .join("");

  try {
    const blobs = await Promise.all(
      grades.map(async (g) => {
        const res = await fetch("/api/items/preview-icon", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            item_def_id: item.id,
            grade: g.code,
            bound,
            burn_active: burn,
            size: 112,
          }),
        });
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return URL.createObjectURL(await res.blob());
      })
    );
    if (state.iwPreviewSeq !== reqToken) {
      blobs.forEach((u) => URL.revokeObjectURL(u));
      return;
    }
    clearPreviewBlobs();
    blobs.forEach((u) => activeBlobUrls.push(u));
    grid.innerHTML = grades
      .map(
        (g, idx) => `<div class="iw-grade-card" style="border-color:${g.color};">
          <img src="${blobs[idx]}" alt="${escapeHtml(item.name)} ${escapeHtml(g.label)}">
          <div class="iw-grade-cap" style="color:${g.color};">${escapeHtml(g.label)}${g.tradable ? " · 可交易" : " · 绑定"}</div>
        </div>`
      )
      .join("");
  } catch (e) {
    grid.innerHTML = `<div class="muted" style="grid-column:1/-1;color:#f87171;">预览渲染失败: ${escapeHtml(e.message)}</div>`;
  }
}

function selectWorkshopItem(defId) {
  const cat = state.itemsCatalog;
  if (!cat) return;
  const item = (cat.items || []).find((x) => x.id === defId);
  if (!item) return;
  state.iwSelectedDefId = defId;
  $("iwSelTitle").textContent = item.name;
  $("iwSelSub").textContent = `${item.id} → ${item.icon_asset_id}`;
  const wbBtn = $("iwBtnOpenWb");
  wbBtn.disabled = !item.blueprint_exists;
  wbBtn.dataset.assetId = item.icon_asset_id;

  const bp = (cat.blueprints || []).find((b) => b.id === item.icon_asset_id);
  const siblings = (bp && bp.catalog_item_def_ids) || [];
  $("iwMetaBox").innerHTML = `
    <div><strong>分类:</strong> ${escapeHtml(item.category_zh)} / ${escapeHtml(item.sub_category_zh)}</div>
    <div><strong>品阶 / 交易:</strong> ${escapeHtml(item.fixed_grade_zh)} · ${item.tradable ? "丙+可交易" : "系统绑定"} · 堆叠上限 ${item.max_stack}</div>
    <div><strong>绑定蓝图:</strong> <code>${escapeHtml(item.icon_asset_id)}</code> (${bp ? `${bp.yaml_bytes} B · ${bp.item_type}` : "未找到"})</div>
    <div><strong>同蓝图绑定 (${siblings.length}):</strong> <span class="muted">${escapeHtml(siblings.slice(0, 8).join(", "))}${siblings.length > 8 ? ` ...(+${siblings.length - 8})` : ""}</span></div>
    <div><strong>产出途径:</strong> <span class="muted">${escapeHtml([...(item.source_maps || []), ...(item.source_activities || [])].join(" / ") || "系统/锻造")}</span></div>
  `;
  renderItemsTable(filteredItems(cat.items));
  renderFiveTierPreview(item);
}

async function runScaffoldFromForm() {
  const item_def_id = ($("iwScafDefId").value || "").trim();
  if (!item_def_id) return toast("请输入目标 ItemDefId", true);
  try {
    const res = await api("/api/items/scaffold", {
      method: "POST",
      body: JSON.stringify({
        item_def_id,
        asset_id: ($("iwScafAssetId").value || "").trim() || null,
        name: ($("iwScafName").value || "").trim() || null,
        item_category: $("iwScafCat").value || null,
        item_type: $("iwScafType").value || null,
        overwrite: Boolean($("iwScafOverwrite").checked),
      }),
    });
    toast(`✓ 已生成蓝图 ${res.id} (${res.stats?.triangles || 0} tris)`);
    const out = $("iwScafOut");
    out.textContent = res.yaml;
    out.classList.remove("hidden");
    await Promise.all([initItemWorkshopIfNeeded(true), refreshAll()]);
  } catch (e) {
    toast("生成蓝图失败: " + e.message, true);
  }
}

export function bindItemWorkshopEvents() {
  $("iwTreeBody")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-iw-cat]");
    if (!btn) return;
    const cat = btn.dataset.iwCat;
    const sub = btn.dataset.iwSub || "";
    if (!sub && state.iwCategory === cat && !state.iwSubCategory) {
      state.iwCategory = "all";
    } else {
      state.iwCategory = cat;
      state.iwSubCategory = sub;
    }
    renderItemWorkshop();
  });

  $("iwBtnResetTree")?.addEventListener("click", () => {
    state.iwCategory = "all";
    state.iwSubCategory = "";
    renderItemWorkshop();
  });

  $("iwModePills")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-iw-filter]");
    if (!btn) return;
    state.iwFilterMode = btn.dataset.iwFilter;
    $("iwModePills").querySelectorAll(".cat-pill").forEach((b) => b.classList.toggle("active", b === btn));
    renderItemWorkshop();
  });

  $("iwSearch")?.addEventListener("input", () => renderItemWorkshop());

  $("iwTableBody")?.addEventListener("click", (e) => {
    const wb = e.target.closest("[data-iw-wb]");
    if (wb) {
      e.stopPropagation();
      openWorkbenchAsset(wb.dataset.iwWb);
      return;
    }
    const row = e.target.closest("[data-iw-select]");
    if (row) selectWorkshopItem(row.dataset.iwSelect);
  });

  const rerenderSelected = () => {
    const item = (state.itemsCatalog?.items || []).find((x) => x.id === state.iwSelectedDefId);
    if (item) renderFiveTierPreview(item);
  };
  $("iwOptBurn")?.addEventListener("change", rerenderSelected);
  $("iwOptBound")?.addEventListener("change", rerenderSelected);
  $("iwBtnOpenWb")?.addEventListener("click", () => {
    const aid = $("iwBtnOpenWb").dataset.assetId;
    if (aid) openWorkbenchAsset(aid);
  });

  $("iwBtnCheck")?.addEventListener("click", async () => {
    try {
      const res = await api("/api/items/check", { method: "POST" });
      toast(
        res.ok
          ? `✓ 双向体检通过: ${res.covered_items}/${res.total_items} 主字典物品 · ${res.total_blueprints} 蓝图 · 0 漂移`
          : `发现 ${res.errors.length} 处同步异常`,
        !res.ok
      );
      await initItemWorkshopIfNeeded(true);
    } catch (e) {
      toast("双向校验失败: " + e.message, true);
    }
  });

  $("iwBtnExportManifest")?.addEventListener("click", async () => {
    try {
      const res = await fetch("/api/items/manifest");
      const text = await res.text();
      const blob = new Blob([text], { type: "application/json;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "xianforge_item_workshop_manifest.json";
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      toast("✓ 已导出物品资产绑定清单 JSON");
    } catch (e) {
      toast("导出清单失败: " + e.message, true);
    }
  });

  $("iwBtnOpenScaffold")?.addEventListener("click", () => $("iwScaffoldBox")?.classList.remove("hidden"));
  $("iwBtnCloseScaffold")?.addEventListener("click", () => $("iwScaffoldBox")?.classList.add("hidden"));
  $("iwBtnRunScaffold")?.addEventListener("click", runScaffoldFromForm);
}
