/**
 * Assets CRUD management table and single-asset Rust build trigger.
 */

import { CAT_LABELS, DYE_LABELS, state, $, toast, api, escapeHtml } from "../state.js";
import { refreshAll, openWorkbenchAsset, openCloneModal } from "../router.js";

export function renderAssetsTable() {
  const q = ($("assetsSearch").value || "").trim().toLowerCase();
  const rows = state.assets.filter((a) => {
    if (state.assetsCat !== "all" && a.category !== state.assetsCat) return false;
    if (
      q &&
      !(
        a.id.toLowerCase().includes(q) ||
        a.name.toLowerCase().includes(q) ||
        (a.description || "").toLowerCase().includes(q)
      )
    ) {
      return false;
    }
    return true;
  });

  $("assetsTableBody").innerHTML = rows
    .map((a) => {
      const thumb = a.built
        ? `<img class="table-thumb" src="${a.preview_gif}?t=${state.cacheBust}" alt="${a.name}">`
        : `<div class="table-thumb" style="display:flex;align-items:center;justify-content:center;color:#556;">待建</div>`;
      const tris = a.stats ? `${a.stats.triangles} tris / ${a.stats.parts} parts` : "--";
      const st = a.built
        ? `<span class="status-tag status-done">已构建</span>`
        : `<span class="status-tag status-running">未构建</span>`;
      const itemMeta = a.category === "item"
        ? (a.unbound_warning
            ? `<div class="muted" style="color:#f87171;">⚠ 未标注分类</div>`
            : `<div class="muted">${escapeHtml(a.item_category || "")}/${escapeHtml(a.item_sub_category || "")} · 绑定 ${a.bound_item_count || 0}</div>`)
        : "";
      return `<tr>
        <td>${thumb}</td>
        <td><strong>${escapeHtml(a.name)}</strong><div class="muted">${a.id}</div></td>
        <td><span class="cat-badge">${CAT_LABELS[a.category] || a.category}</span>${itemMeta}</td>
        <td>
          ${a.dye_preset ? `<span class="pill gold">${DYE_LABELS[a.dye_preset] || a.dye_preset}</span> ` : ""}
          <span class="muted">${escapeHtml((a.description || "").slice(0, 38))}</span>
        </td>
        <td class="muted">${tris}</td>
        <td>${st}</td>
        <td>
          <div class="row-actions">
            <button class="btn small secondary" data-act="wb" data-id="${a.id}">工作台</button>
            <button class="btn small primary" data-act="build" data-id="${a.id}">构建</button>
            <button class="btn small secondary" data-act="clone" data-id="${a.id}">克隆</button>
            <button class="btn small danger" data-act="del" data-id="${a.id}">删除</button>
          </div>
        </td>
      </tr>`;
    })
    .join("");
}

export async function buildSingleAsset(id, inlineYaml = null) {
  try {
    toast(`Rust 引擎正在构建 ${id}...`);
    const body = inlineYaml ? { yaml: inlineYaml } : {};
    const res = await api(`/api/build/${encodeURIComponent(id)}`, {
      method: "POST",
      body: JSON.stringify(body),
    });
    const r = res.report || {};
    toast(`✓ ${id} 构建完成 (${r.total_frames || 0} 帧, ${r.duration_ms || 0}ms)`);
    await refreshAll();
  } catch (e) {
    toast(`构建 ${id} 失败: ` + e.message, true);
  }
}

export function bindAssetsEvents() {
  $("assetsCatPills").addEventListener("click", (e) => {
    const b = e.target.closest(".cat-pill");
    if (!b) return;
    state.assetsCat = b.dataset.cat;
    $("assetsCatPills")
      .querySelectorAll(".cat-pill")
      .forEach((x) => x.classList.toggle("active", x === b));
    renderAssetsTable();
  });

  $("assetsSearch").addEventListener("input", renderAssetsTable);

  $("assetsTableBody").addEventListener("click", async (e) => {
    const btn = e.target.closest("[data-act]");
    if (!btn) return;
    const { act, id } = btn.dataset;
    if (act === "wb") {
      openWorkbenchAsset(id);
    } else if (act === "build") {
      buildSingleAsset(id);
    } else if (act === "clone") {
      openCloneModal(id);
    } else if (act === "del") {
      if (!confirm(`确定删除蓝图 '${id}' 及其构建产物吗？`)) return;
      try {
        await api(`/api/asset/${encodeURIComponent(id)}`, { method: "DELETE" });
        toast(`已删除 ${id}`);
        refreshAll();
      } catch (err) {
        toast("删除失败: " + err.message, true);
      }
    }
  });
}
