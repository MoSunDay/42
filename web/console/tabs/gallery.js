/**
 * Finished asset acceptance gallery grid and sprite-sheet lightbox inspector.
 */

import { CAT_LABELS, state, $, escapeHtml } from "../state.js";
import { openWorkbenchAsset } from "../router.js";

export function renderGallery() {
  const q = ($("gallerySearch").value || "").trim().toLowerCase();
  const list = state.assets.filter((a) => {
    if (state.galleryCat !== "all" && a.category !== state.galleryCat) return false;
    if (q && !(a.id.toLowerCase().includes(q) || a.name.toLowerCase().includes(q))) return false;
    return true;
  });

  $("galleryGrid").innerHTML = list
    .map((a) => {
      const gif = a.built ? `${a.preview_gif}?t=${state.cacheBust}` : "";
      const corner = a.portrait_url
        ? `<img class="corner-badge" src="${a.portrait_url}?t=${state.cacheBust}" alt="portrait">`
        : a.icon_url
        ? `<img class="corner-badge" src="${a.icon_url}?t=${state.cacheBust}" alt="icon">`
        : "";
      const tris = a.stats ? `${a.stats.triangles} tris` : "未构建";
      return `<div class="g-card" data-inspect="${a.id}">
        <div class="g-stage">
          ${gif ? `<img class="main-gif" src="${gif}" alt="${a.name}">` : `<span class="muted">点击构建预览</span>`}
          ${corner}
        </div>
        <div class="g-meta">
          <div class="g-title"><span>${escapeHtml(a.name)}</span><span class="cat-badge">${CAT_LABELS[a.category] || a.category}</span></div>
          <div class="g-sub">${a.id} · ${tris}</div>
        </div>
      </div>`;
    })
    .join("");
}

export function openInspector(id) {
  const a = state.assets.find((x) => x.id === id);
  if (!a) return;
  state.inspAsset = a;
  $("inspTitle").textContent = `${a.name} (${a.id})`;
  $("inspSub").textContent = `${CAT_LABELS[a.category] || a.category} · ${a.description || ""}`;
  $("inspMainGif").src = a.built ? `${a.preview_gif}?t=${state.cacheBust}` : "";

  const anims = Object.keys(a.animations || {});
  $("inspAnimTabs").innerHTML = anims
    .map(
      (an, i) =>
        `<button class="btn small ${i === 0 ? "primary" : "secondary"}" data-insp-anim="${an}">${an}</button>`
    )
    .join("");

  const badgeUrl = a.portrait_url || a.icon_url;
  $("inspBadgeBox").innerHTML = badgeUrl
    ? `<img class="big-badge" src="${badgeUrl}?t=${state.cacheBust}" alt="badge"><div class="muted" style="text-align:center;margin-top:6px;">${a.portrait_url ? "256px HUD 人物头像" : "128px 珍品装备图标"}</div>`
    : `<div class="muted">该品类无独立头像框</div>`;

  const links = [];
  if (a.atlas_url) links.push(`<a class="btn small secondary" href="${a.atlas_url}" target="_blank">atlas.json</a>`);
  if (a.glb_url) links.push(`<a class="btn small primary" href="${a.glb_url}" download>下载 .GLB 3D</a>`);
  $("inspLinks").innerHTML = links.join("");

  let extras = "";
  if (a.turnaround_url) {
    extras += `<div style="margin-bottom:14px;"><div class="muted">8 方向转面检视表</div><img class="insp-extra-img" src="${a.turnaround_url}?t=${state.cacheBust}"></div>`;
  }
  if (a.contact_url) {
    extras += `<div style="margin-bottom:14px;"><div class="muted">全动作状态对比表</div><img class="insp-extra-img" src="${a.contact_url}?t=${state.cacheBust}"></div>`;
  }
  $("inspExtraSheets").innerHTML = extras;

  const sheetSel = $("inspSheetSelect");
  sheetSel.innerHTML = anims
    .map((an) => `<option value="/dist/${a.id}/sheet_${an}.png">sheet_${an}.png</option>`)
    .join("");
  $("inspSheetImg").src = anims.length
    ? `/dist/${a.id}/sheet_${anims[0]}.png?t=${state.cacheBust}`
    : "";

  $("modalInspect").classList.remove("hidden");
}

export function bindGalleryEvents() {
  $("galleryCatPills").addEventListener("click", (e) => {
    const b = e.target.closest(".cat-pill");
    if (!b) return;
    state.galleryCat = b.dataset.cat;
    $("galleryCatPills")
      .querySelectorAll(".cat-pill")
      .forEach((x) => x.classList.toggle("active", x === b));
    renderGallery();
  });

  $("gallerySearch").addEventListener("input", renderGallery);
  $("galleryGrid").addEventListener("click", (e) => {
    const card = e.target.closest("[data-inspect]");
    if (card) openInspector(card.dataset.inspect);
  });

  $("inspAnimTabs").addEventListener("click", (e) => {
    const b = e.target.closest("[data-insp-anim]");
    if (!b || !state.inspAsset) return;
    $("inspAnimTabs")
      .querySelectorAll("button")
      .forEach((x) => {
        x.classList.toggle("primary", x === b);
        x.classList.toggle("secondary", x !== b);
      });
    $("inspMainGif").src = `/dist/${state.inspAsset.id}/preview_${b.dataset.inspAnim}.gif?t=${state.cacheBust}`;
  });

  $("inspSheetSelect").addEventListener("change", () => {
    $("inspSheetImg").src = `${$("inspSheetSelect").value}?t=${state.cacheBust}`;
  });

  document.querySelectorAll(".bg-sw").forEach((b) =>
    b.addEventListener("click", () => {
      const w = $("inspSheetWrap");
      w.className = "sheet-viewport bg-" + b.dataset.bg;
    })
  );

  $("inspOpenWb").addEventListener("click", () => {
    if (!state.inspAsset) return;
    $("modalInspect").classList.add("hidden");
    openWorkbenchAsset(state.inspAsset.id);
  });
}
