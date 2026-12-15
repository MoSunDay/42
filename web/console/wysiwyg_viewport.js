/**
 * Pure-functional (zero classes!) Studio WYSIWYG Multi-Channel Preview &
 * Before/After Curtain Split Comparator (`web/console/wysiwyg_viewport.js`).
 */

import { state } from "./state.js";

const createInitialViewportState = () => ({
  enabled: false,
  biome: "M01",
  channel: "final",
  beforeChannel: "albedo",
  yawDeg: 28,
  beforeUrl: null,
  afterUrl: null,
});

const fetchPreviewBlobUrl = async ({ id, biome, channel, yawDeg }) => {
  const res = await fetch("/api/preview/wysiwyg", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id, biome, channel, yaw_deg: yawDeg, width: 384, height: 384 }),
  });
  if (!res.ok) throw new Error(`Preview HTTP ${res.status}`);
  return URL.createObjectURL(await res.blob());
};

const revokeUrl = (url) => {
  if (url) URL.revokeObjectURL(url);
};

export const bindWysiwygViewportEvents = () => {
  let vp = createInitialViewportState();
  const splitWrap = document.getElementById("wbWysiwygSplit");
  const imgBefore = document.getElementById("wbWysiwygBefore");
  const imgAfter = document.getElementById("wbWysiwygAfter");
  const slider = document.getElementById("wbWysiwygSlider");
  const biomeSel = document.getElementById("wbBiomeSelect");
  const btnToggle = document.getElementById("wbBtnToggleWysiwyg");
  const btnInspect = document.getElementById("wbBtnInspectGraph");
  const statusEl = document.getElementById("wbGraphInspectStatus");
  if (!splitWrap || !btnToggle) return;

  const refreshPreview = async () => {
    const assetId = state.activeAssetId || "hero_jianxiake";
    if (!vp.enabled) return;
    if (statusEl) statusEl.textContent = `渲染 ${assetId} (${vp.biome}/${vp.channel})...`;
    try {
      const [afterUrl, beforeUrl] = await Promise.all([
        fetchPreviewBlobUrl({ id: assetId, biome: vp.biome, channel: vp.channel, yawDeg: vp.yawDeg }),
        fetchPreviewBlobUrl({ id: assetId, biome: vp.biome, channel: vp.beforeChannel, yawDeg: vp.yawDeg }),
      ]);
      revokeUrl(vp.afterUrl);
      revokeUrl(vp.beforeUrl);
      vp = { ...vp, afterUrl, beforeUrl };
      if (imgAfter) imgAfter.src = afterUrl;
      if (imgBefore) imgBefore.src = beforeUrl;
      if (statusEl) statusEl.textContent = `对比: 左 ${vp.beforeChannel} | 右 ${vp.channel} (${vp.biome})`;
    } catch (err) {
      if (statusEl) statusEl.textContent = `预览失败: ${err.message}`;
    }
  };

  btnToggle.addEventListener("click", () => {
    vp = { ...vp, enabled: !vp.enabled };
    splitWrap.classList.toggle("active", vp.enabled);
    btnToggle.classList.toggle("primary", vp.enabled);
    if (vp.enabled) refreshPreview();
  });

  if (biomeSel) {
    biomeSel.addEventListener("change", () => {
      vp = { ...vp, biome: biomeSel.value };
      if (vp.enabled) refreshPreview();
    });
  }

  document.querySelectorAll("[data-wysiwyg-ch]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const ch = btn.getAttribute("data-wysiwyg-ch") || "final";
      vp = { ...vp, channel: ch, enabled: true };
      splitWrap.classList.add("active");
      btnToggle.classList.add("primary");
      refreshPreview();
    });
  });

  if (slider) {
    slider.addEventListener("input", () => {
      splitWrap.style.setProperty("--split", `${slider.value}%`);
    });
  }

  if (btnInspect) {
    btnInspect.addEventListener("click", async () => {
      const assetId = state.activeAssetId || "vfx_sword_rain";
      if (statusEl) statusEl.textContent = "图谱检验中...";
      try {
        const res = await fetch("/api/graph/inspect", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ id: assetId }),
        });
        const data = await res.json();
        if (statusEl) statusEl.textContent = data.ok ? `${data.kind}: ${data.summary}` : (data.error || "非声明式图谱资产");
      } catch (err) {
        if (statusEl) statusEl.textContent = `检视异常: ${err.message}`;
      }
    });
  }
};
