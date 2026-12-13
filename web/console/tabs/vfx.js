/**
 * XianForge Studio 「⚡ 动效演武工坊」:
 * 39+ VFX library, Dual-Actor 1v1/1v5 WebGL2 Additive+Bloom stage,
 * 4-track draggable choreography timeline, synced 3-beat SFX audition,
 * and live CombatMotionSpec slider tuning & YAML write-back (zero JS `class`).
 */

import { createXianWebGLEngine } from "../../webgl_engine.js";
import { state, $, toast, api } from "../state.js";
import { openWorkbenchAsset } from "../router.js";
import { createMotionDojoController } from "./vfx_dojo_timeline.js";

const actorIrCache = new Map();
let dojoCtrl = null;
let dojoCasterId = "hero_jianxiake";
let dojoTargetId = "boss_star_mansion";
let liveTuneTimer = null;

const STAGE_NAMES = ["Windup 蓄势", "Approach 弹道", "Impact 爆发", "Recovery 余韵"];

const ensureDojoController = () => {
  if (dojoCtrl) return dojoCtrl;
  dojoCtrl = createMotionDojoController({
    getEngine: () => state.vfxEngine,
    onHitOffsetChanged: (offset) => {
      if ($("vfxSlHitOffset")) $("vfxSlHitOffset").value = offset.toFixed(2);
      if ($("vfxValHitOffset")) $("vfxValHitOffset").textContent = offset.toFixed(2);
    },
    onStageUiUpdate: ({ t, bounds, stageIdx, inHitstop }) => {
      const scrub = $("vfxFrameScrub");
      if (scrub && bounds.totalSec > 0.01) {
        scrub.value = String(Math.round((t / bounds.totalSec) * 1000));
      }
      const badge = $("vfxFrameBadge");
      if (badge) {
        const hs = inHitstop ? " · ⚡HITSTOP" : "";
        badge.textContent = `${t.toFixed(2)}s / ${bounds.totalSec.toFixed(2)}s · ${STAGE_NAMES[stageIdx] || ""}${hs}`;
      }
    },
  });
  return dojoCtrl;
};

const fetchActorIr = async (actorId) => {
  if (!actorId) return null;
  if (actorIrCache.has(actorId)) return actorIrCache.get(actorId);
  try {
    const res = await api(`/api/asset/${encodeURIComponent(actorId)}`);
    if (res && res.ir) {
      actorIrCache.set(actorId, res.ir);
      return res.ir;
    }
  } catch (_) {}
  return null;
};

const syncDualActorsToStage = async () => {
  const eng = ensureVfxStudioEngine();
  const ctrl = ensureDojoController();
  if (!eng) return;
  const [casterIr, targetIr] = await Promise.all([
    fetchActorIr(dojoCasterId),
    fetchActorIr(dojoTargetId),
  ]);
  const specs = [];
  if (casterIr) {
    specs.push({ id: dojoCasterId, role: "caster", ir: casterIr, animName: "idle", pos: [-1.45, 0, 0.72], yawDeg: 62 });
  }
  if (targetIr) {
    for (const pos of ctrl.targetPositions()) {
      specs.push({ id: dojoTargetId, role: "target", ir: targetIr, animName: "idle", pos, yawDeg: -118 });
    }
  }
  eng.setStageActors(specs);
  ctrl.replay(false);
};

export function ensureVfxStudioEngine() {
  if (state.vfxEngine) return state.vfxEngine;
  const canvas = $("vfxStageCanvas");
  if (!canvas) return null;
  try {
    state.vfxEngine = createXianWebGLEngine(canvas);
    state.vfxEngine.yawDeg = 28;
    state.vfxEngine.pitchDeg = 26;
    state.vfxEngine.showOutline = false;
    state.vfxEngine.enableBloom = $("chkDojoBloom") ? $("chkDojoBloom").checked : true;
    state.vfxEngine.playbackSpeed = state.vfxSpeed;
    const ctrl = ensureDojoController();
    state.vfxEngine.onTickFrame = (dt) => ctrl.tick(dt);
  } catch (err) {
    toast("VFX WebGL2 引擎初始化失败: " + err.message, true);
  }
  return state.vfxEngine;
}

const populateActorSelects = async () => {
  try {
    const res = await api("/api/vfx/actors");
    const list = res.actors || [];
    const cSel = $("dojoCasterSelect");
    const tSel = $("dojoTargetSelect");
    if (!list.length || !cSel || !tSel) return;
    const html = list.map((a) => `<option value="${a.id}">${a.name} (${a.id})</option>`).join("");
    cSel.innerHTML = html;
    tSel.innerHTML = html;
    if (list.some((a) => a.id === dojoCasterId)) cSel.value = dojoCasterId;
    if (list.some((a) => a.id === dojoTargetId)) tSel.value = dojoTargetId;
    else if (list.length > 1) {
      dojoTargetId = list[1].id;
      tSel.value = dojoTargetId;
    }
  } catch (_) {}
};

export async function initVfxStudioIfNeeded() {
  ensureVfxStudioEngine();
  if (!state.vfxSkills.length) {
    try {
      const [res] = await Promise.all([api("/api/vfx/skills"), populateActorSelects()]);
      state.vfxSkills = res.skills || [];
      renderVfxSkillList();
      await syncDualActorsToStage();
      if (!state.vfxActiveId && state.vfxSkills.length) {
        await selectVfxSkill(state.vfxSkills[0].id);
      }
    } catch (err) {
      toast("加载技能特效库失败: " + err.message, true);
    }
  } else {
    renderVfxSkillList();
  }
}

export function renderVfxSkillList() {
  const listEl = $("vfxSkillList");
  if (!listEl) return;
  const q = ($("vfxSearch")?.value || "").trim().toLowerCase();
  const filtered = state.vfxSkills.filter((it) => {
    if (state.vfxSchoolFilter !== "all" && it.school !== state.vfxSchoolFilter) return false;
    if (q && !`${it.id} ${it.skill_name} ${it.name} ${it.school_cn}`.toLowerCase().includes(q)) return false;
    return true;
  });
  listEl.innerHTML =
    filtered
      .map(
        (it) => `<button type="button" class="vfx-item-btn ${it.id === state.vfxActiveId ? "active" : ""}" data-vid="${it.id}">
        <img src="${it.icon_url}" width="38" height="38" alt="" loading="lazy">
        <div class="vfx-item-meta">
          <div class="vfx-item-name">${it.skill_name || it.name}</div>
          <div class="vfx-item-sub">${it.school_cn} · ${it.frames}f · ${it.sfx_id || it.id}</div>
        </div>
        <span class="vfx-dot" style="background:${it.primary_color};"></span>
      </button>`
      )
      .join("") || `<div class="muted" style="padding:12px;">无匹配技能特效</div>`;
}

const populateVfxTuneControls = (item) => {
  if (!item) return;
  $("vfxColPrimary").value = item.primary_color || "#60a5fa";
  $("vfxColSecondary").value = item.secondary_color || "#f5c964";
  $("vfxColAccent").value = item.accent_color || "#fff8e1";
  $("vfxSlFrames").value = item.frames || 18;
  $("vfxValFrames").textContent = String(item.frames || 18);
  $("vfxSlDur").value = Number(item.duration || 0.68).toFixed(2);
  $("vfxValDur").textContent = Number(item.duration || 0.68).toFixed(2);
  $("vfxSlGlow").value = Number(item.glow_intensity || 1.25).toFixed(2);
  $("vfxValGlow").textContent = Number(item.glow_intensity || 1.25).toFixed(2);
  $("vfxSlParticles").value = Number(item.particle_density || 1.0).toFixed(2);
  $("vfxValParticles").textContent = Number(item.particle_density || 1.0).toFixed(2);
  $("vfxSlScale").value = Number(item.scale || 1.0).toFixed(2);
  $("vfxValScale").textContent = Number(item.scale || 1.0).toFixed(2);
  $("vfxSlShake").value = Number(item.shake_amp || 0.08).toFixed(2);
  $("vfxValShake").textContent = Number(item.shake_amp || 0.08).toFixed(2);
  if ($("vfxSlHitstop")) $("vfxSlHitstop").value = String(item.hitstop_ms ?? 40);
  if ($("vfxValHitstop")) $("vfxValHitstop").textContent = String(item.hitstop_ms ?? 40);
  if ($("vfxSlHitOffset")) $("vfxSlHitOffset").value = Number(item.hit_frame_offset_sec || 0).toFixed(2);
  if ($("vfxValHitOffset")) $("vfxValHitOffset").textContent = Number(item.hit_frame_offset_sec || 0).toFixed(2);
};

const readTuningPayload = (saveYaml) => ({
  id: state.vfxActiveId,
  primary_color: $("vfxColPrimary").value,
  secondary_color: $("vfxColSecondary").value,
  accent_color: $("vfxColAccent").value,
  frames: Number($("vfxSlFrames").value),
  duration: Number($("vfxSlDur").value),
  glow_intensity: Number($("vfxSlGlow").value),
  particle_density: Number($("vfxSlParticles").value),
  scale: Number($("vfxSlScale").value),
  shake_amp: Number($("vfxSlShake").value),
  hitstop_ms: Number($("vfxSlHitstop")?.value || 40),
  hit_frame_offset_sec: Number($("vfxSlHitOffset")?.value || 0),
  save: !!saveYaml,
});

export async function selectVfxSkill(vfxId) {
  const item = state.vfxSkills.find((s) => s.id === vfxId);
  if (!item) return;
  state.vfxActiveId = vfxId;
  renderVfxSkillList();
  populateVfxTuneControls(item);

  $("vfxStageTitle").textContent = `${item.skill_name || item.name} (${item.id})`;
  $("vfxStageSub").textContent = `${item.school_cn} · 三拍音效 ${item.windup_sfx || "charge"} → ${item.impact_sfx || item.sfx_id}${item.tail_sfx ? " → " + item.tail_sfx : ""}`;
  const ico = $("vfxActiveIcon");
  if (ico) { ico.src = item.icon_url; ico.style.display = "block"; }
  const stages = item.stages || ["蓄势", "弹道", "爆发", "余韵"];
  document.querySelectorAll("#vfxStagesRow .vfx-stage-pill").forEach((el, i) => {
    el.textContent = `${i + 1}. ${stages[i] || ""}`;
  });

  try {
    const res = await api(`/api/asset/${encodeURIComponent(vfxId)}`);
    const eng = ensureVfxStudioEngine();
    const ctrl = ensureDojoController();
    if (eng && res.ir) {
      eng.loadIR(res.ir);
      eng.playbackSpeed = state.vfxSpeed;
      ctrl.setSpec(item, $("dojoMultiTimeline"));
      ctrl.replay(false);
      $("btnVfxPlayPause").textContent = "⏸ 暂停";
      $("vfxTrisBadge").textContent = `${res.ir.triangles || 0} tris`;
      $("vfxTuneStatus").textContent = `已加载 ${vfxId} (${res.ir.triangles || 0} 三角面 · 4轨时间轴就绪)`;
    }
  } catch (err) {
    toast("编译特效预览失败: " + err.message, true);
  }
}

export async function applyVfxTuning(saveYaml) {
  if (!state.vfxActiveId) return;
  const payload = readTuningPayload(saveYaml);
  try {
    const res = await api("/api/vfx/tune", { method: "POST", body: JSON.stringify(payload) });
    const eng = ensureVfxStudioEngine();
    const ctrl = ensureDojoController();
    if (eng && res.ir) eng.loadIR(res.ir);
    const item = state.vfxSkills.find((s) => s.id === state.vfxActiveId);
    if (item) {
      Object.assign(item, payload);
      ctrl.setSpec(item, $("dojoMultiTimeline"));
    }
    renderVfxSkillList();
    $("vfxTrisBadge").textContent = `${res.triangles || 0} tris`;
    $("vfxTuneStatus").textContent = saveYaml
      ? `✓ 已写回 CombatMotionSpec -> ${res.path} (${res.triangles} tris)`
      : `⚡ 实时热生效预览 (${res.triangles} tris · 未落盘)`;
    if (saveYaml) toast(`已将 CombatMotionSpec 参数写回 ${state.vfxActiveId}.yaml`);
  } catch (err) {
    toast("VFX 精调失败: " + err.message, true);
  }
}

export function bindVfxStudioEvents() {
  const ctrl = ensureDojoController();

  $("vfxSchoolPills")?.addEventListener("click", (e) => {
    const b = e.target.closest("[data-vschool]");
    if (!b) return;
    state.vfxSchoolFilter = b.dataset.vschool;
    $("vfxSchoolPills").querySelectorAll("[data-vschool]").forEach((x) => {
      x.classList.toggle("active", x.dataset.vschool === state.vfxSchoolFilter);
    });
    renderVfxSkillList();
  });

  $("vfxSearch")?.addEventListener("input", () => renderVfxSkillList());
  $("vfxSkillList")?.addEventListener("click", (e) => {
    const b = e.target.closest("[data-vid]");
    if (b) selectVfxSkill(b.dataset.vid);
  });

  $("dojoCasterSelect")?.addEventListener("change", (e) => {
    dojoCasterId = e.target.value;
    syncDualActorsToStage();
  });
  $("dojoTargetSelect")?.addEventListener("change", (e) => {
    dojoTargetId = e.target.value;
    syncDualActorsToStage();
  });
  for (const btnId of ["btnDojo1v1", "btnDojo1v5"]) {
    $(btnId)?.addEventListener("click", () => {
      const f = $(btnId).dataset.formation;
      ctrl.setFormation(f);
      $("btnDojo1v1")?.classList.toggle("active", f === "1v1");
      $("btnDojo1v5")?.classList.toggle("active", f === "1v5");
      syncDualActorsToStage();
    });
  }
  $("chkDojoBloom")?.addEventListener("change", (e) => {
    if (state.vfxEngine) state.vfxEngine.enableBloom = e.target.checked;
  });
  $("chkDojoAudio")?.addEventListener("change", (e) => ctrl.setAudioEnabled(e.target.checked));

  $("vfxSpeedBar")?.addEventListener("click", (e) => {
    const b = e.target.closest("[data-vspeed]");
    if (!b) return;
    state.vfxSpeed = Number(b.dataset.vspeed) || 1.0;
    if (state.vfxEngine) state.vfxEngine.playbackSpeed = state.vfxSpeed;
    $("vfxSpeedBar").querySelectorAll("[data-vspeed]").forEach((x) => {
      x.classList.toggle("active", Number(x.dataset.vspeed) === state.vfxSpeed);
    });
  });

  $("btnVfxPlayPause")?.addEventListener("click", () => {
    const next = !ctrl.isPlaying();
    ctrl.setPlaying(next);
    $("btnVfxPlayPause").textContent = next ? "⏸ 暂停" : "▶ 播放";
  });
  $("btnVfxReplay")?.addEventListener("click", () => {
    ctrl.replay(true);
    $("btnVfxPlayPause").textContent = "⏸ 暂停";
  });
  $("btnVfxStepPrev")?.addEventListener("click", () => {
    ctrl.stepFrame(-1);
    $("btnVfxPlayPause").textContent = "▶ 播放";
  });
  $("btnVfxStepNext")?.addEventListener("click", () => {
    ctrl.stepFrame(1);
    $("btnVfxPlayPause").textContent = "▶ 播放";
  });
  $("btnVfxOpenWb")?.addEventListener("click", () => {
    if (state.vfxActiveId) openWorkbenchAsset(state.vfxActiveId);
  });

  $("vfxFrameScrub")?.addEventListener("input", (e) => {
    ctrl.seekNorm((Number(e.target.value) || 0) / 1000);
    $("btnVfxPlayPause").textContent = "▶ 播放";
  });
  $("vfxStagesRow")?.addEventListener("click", (e) => {
    const p = e.target.closest("[data-stage]");
    if (p) {
      ctrl.jumpToStage(Number(p.dataset.stage) || 0);
      $("btnVfxPlayPause").textContent = "▶ 播放";
    }
  });

  window.addEventListener("keydown", (ev) => {
    if (!$("tab-vfx")?.classList.contains("active")) return;
    if (ev.target && ["INPUT", "TEXTAREA", "SELECT"].includes(ev.target.tagName)) return;
    if (ev.key === "ArrowLeft") { ev.preventDefault(); ctrl.stepFrame(-1); $("btnVfxPlayPause").textContent = "▶ 播放"; }
    else if (ev.key === "ArrowRight") { ev.preventDefault(); ctrl.stepFrame(1); $("btnVfxPlayPause").textContent = "▶ 播放"; }
  });

  const scheduleLiveUpdate = () => {
    const item = state.vfxSkills.find((s) => s.id === state.vfxActiveId);
    if (item) {
      Object.assign(item, readTuningPayload(false));
      ctrl.setSpec(item, $("dojoMultiTimeline"));
    }
    clearTimeout(liveTuneTimer);
    liveTuneTimer = setTimeout(() => applyVfxTuning(false), 180);
  };

  for (const [slId, valId, fmt] of [
    ["vfxSlFrames", "vfxValFrames", (v) => String(v)],
    ["vfxSlDur", "vfxValDur", (v) => Number(v).toFixed(2)],
    ["vfxSlGlow", "vfxValGlow", (v) => Number(v).toFixed(2)],
    ["vfxSlParticles", "vfxValParticles", (v) => Number(v).toFixed(2)],
    ["vfxSlScale", "vfxValScale", (v) => Number(v).toFixed(2)],
    ["vfxSlShake", "vfxValShake", (v) => Number(v).toFixed(2)],
    ["vfxSlHitstop", "vfxValHitstop", (v) => String(v)],
    ["vfxSlHitOffset", "vfxValHitOffset", (v) => Number(v).toFixed(2)],
  ]) {
    $(slId)?.addEventListener("input", (e) => {
      $(valId).textContent = fmt(e.target.value);
      scheduleLiveUpdate();
    });
  }

  $("btnVfxApplyPreview")?.addEventListener("click", () => applyVfxTuning(false));
  $("btnVfxSaveYaml")?.addEventListener("click", () => applyVfxTuning(true));
  $("btnVfxExportIcons")?.addEventListener("click", async () => {
    try {
      const res = await api("/api/vfx/export-icons", { method: "POST" });
      toast(`成功导出 ${res.total_icons} 枚程序化技能与状态图标 PNG!`);
      const wrap = $("vfxIconSheetWrap");
      const img = $("vfxIconSheetImg");
      if (wrap && img && res.sheet_url) {
        img.src = `${res.sheet_url}?t=${Date.now()}`;
        wrap.classList.remove("hidden");
      }
      $("vfxTuneStatus").textContent = `✓ 已导出 ${res.skill_icons} 技能/被动 + ${res.status_icons} 状态图标 -> ${res.out_dir}`;
    } catch (err) {
      toast("图标导出失败: " + err.message, true);
    }
  });
}
