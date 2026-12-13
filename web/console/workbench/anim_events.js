/**
 * Pure-functional Workbench Animation Keyframe & Event Marker Drawer.
 * Manages declarative HitFrame / WeaponTrailStart / WeaponTrailEnd / SfxCue / VfxCue markers,
 * per-frame bone pose micro-adjustments, `/api/mutate` YAML write-back, and live 3D weapon-tip
 * trail arc + HitFrame starburst reticle visualization in the WebGL2 viewport.
 */

import { evalBones } from "../../webgl/engine.js";
import { state, $, toast, api, escapeHtml } from "../state.js";

const KIND_META = {
  hit_frame: { tag: "◆ HitFrame", color: "#fde047" },
  weapon_trail_start: { tag: "⚔ TrailStart", color: "#38bdf8" },
  weapon_trail_end: { tag: "⚔ TrailEnd", color: "#818cf8" },
  sfx_cue: { tag: "♪ SfxCue", color: "#f59e0b" },
  vfx_cue: { tag: "✦ VfxCue", color: "#c084fc" },
  camera_impulse: { tag: "📷 Camera", color: "#fb7185" },
  hitstop_cue: { tag: "⏸ Hitstop", color: "#f43f5e" },
};

let draftEvents = [];
let activeClipKey = "";

const getActiveClipName = () => state.wbEngine?.animName || $("wbAnimSelect")?.value || "idle";

const getActiveClip = () => {
  const ir = state.wbIr;
  if (!ir?.animations) return null;
  return ir.animations[getActiveClipName()] || null;
};

const currentNormT = () => {
  const clip = getActiveClip();
  if (!clip || clip.frames <= 1) return 0;
  const fi = state.wbEngine ? state.wbEngine.frameIdx : Number($("wbFrameRange")?.value || 0);
  return Math.max(0, Math.min(1, fi / Math.max(1, clip.frames - 1)));
};

function findStrikeBoneAndTip(ir) {
  const bones = ir?.bone_order || Object.keys(ir?.bones || {});
  const pref = ["weapon_r", "weapon_l", "hand_r", "arm_r", "claw_r", "jaw", "head", "torso"];
  const bone = pref.find((b) => bones.includes(b)) || bones[0] || null;
  if (!bone) return { bone: null, tip: [0, 0.2, 0.15] };
  let best = [0, 0.22, 0.12];
  let bestDist2 = -1;
  for (const p of ir.parts || []) {
    if (p.bone !== bone || !p.vertices?.length) continue;
    for (let i = 0; i < p.vertices.length; i += 3) {
      const x = p.vertices[i];
      const y = p.vertices[i + 1];
      const z = p.vertices[i + 2];
      const d2 = x * x + y * y + z * z;
      if (d2 > bestDist2) {
        bestDist2 = d2;
        best = [x, y, z];
      }
    }
  }
  return { bone, tip: best };
}

function sampleWorldTip(ir, clipName, clip, normT, bone, tip) {
  const maxIdx = Math.max(1, (clip.frame_poses?.length || 1) - 1);
  const exact = Math.max(0, Math.min(1, normT)) * maxIdx;
  const fi = Math.min(maxIdx, Math.floor(exact));
  const sub = exact - fi;
  const step = 1 / Math.max(1, clip.fps || 8);
  const res = evalBones(
    {
      ir,
      animName: clipName,
      frameIdx: fi,
      playing: true,
      _animAccum: sub * step,
      _blendFromPose: null,
      _blendDur: 0,
      _blendTime: 0,
    },
    false
  );
  const m = res.world[bone];
  if (!m) return [0, 0.8, 0];
  return [
    m[0] * tip[0] + m[4] * tip[1] + m[8] * tip[2] + m[12],
    m[1] * tip[0] + m[5] * tip[1] + m[9] * tip[2] + m[13],
    m[2] * tip[0] + m[6] * tip[1] + m[10] * tip[2] + m[14],
  ];
}

export function refreshAnimOverlay3D() {
  const eng = state.wbEngine;
  if (!eng) return;
  const enabled = Boolean($("aeShowOverlay")?.checked) && !$("wbPaneAnim")?.classList.contains("hidden");
  const clip = getActiveClip();
  if (!enabled || !state.wbIr || !clip || !clip.frame_poses?.length) {
    eng.animOverlay = null;
    return;
  }
  const clipName = getActiveClipName();
  const { bone, tip } = findStrikeBoneAndTip(state.wbIr);
  if (!bone) {
    eng.animOverlay = null;
    return;
  }
  const tsEv = draftEvents.find((e) => e.kind === "weapon_trail_start");
  const teEv = draftEvents.find((e) => e.kind === "weapon_trail_end");
  const hitEv = draftEvents.find((e) => e.kind === "hit_frame");
  const t0 = tsEv ? Number(tsEv.norm_t) : hitEv ? Math.max(0, Number(hitEv.norm_t) - 0.22) : 0.15;
  const t1 = teEv ? Number(teEv.norm_t) : hitEv ? Math.min(1, Number(hitEv.norm_t) + 0.22) : 0.72;

  const trailPoints = [];
  if (t1 > t0 + 0.01 && (tsEv || teEv || hitEv || clipName === "attack")) {
    const steps = 18;
    for (let i = 0; i <= steps; i++) {
      const nt = t0 + ((t1 - t0) * i) / steps;
      trailPoints.push(sampleWorldTip(state.wbIr, clipName, clip, nt, bone, tip));
    }
  }
  const hitPoint = hitEv ? sampleWorldTip(state.wbIr, clipName, clip, Number(hitEv.norm_t), bone, tip) : null;
  const hitActive = Boolean(hitEv && Math.abs(currentNormT() - Number(hitEv.norm_t)) <= 0.12);
  eng.animOverlay = { enabled: true, trailPoints, hitPoint, hitActive };
}

export function renderAnimEventsPanel(forceReloadEvents = false) {
  const pane = $("wbPaneAnim");
  if (!pane) return;
  const clipName = getActiveClipName();
  const clip = getActiveClip();
  const key = `${state.wbAssetId || ""}:${clipName}`;
  if (forceReloadEvents || key !== activeClipKey) {
    activeClipKey = key;
    draftEvents = (clip?.events || []).map((ev) => ({ ...ev }));
  }

  const fi = state.wbEngine ? state.wbEngine.frameIdx : 0;
  const total = clip?.frames || 1;
  const nt = currentNormT();
  if ($("aeClipTitle")) $("aeClipTitle").textContent = `动作: ${clipName} (${total}f @ ${clip?.fps || 8}fps)`;
  if ($("aeClipMeta")) $("aeClipMeta").textContent = `当前帧 #${fi + 1}/${total} · norm_t = ${nt.toFixed(3)} · ${draftEvents.length} 个事件`;

  // Populate bone picker
  const bSel = $("aeBoneSelect");
  if (bSel && state.wbIr) {
    const prev = bSel.value;
    const bones = state.wbIr.bone_order || Object.keys(state.wbIr.bones || {});
    bSel.innerHTML = bones.map((b) => `<option value="${b}">${b}</option>`).join("");
    if (bones.includes(prev)) bSel.value = prev;
    else if (state.edSelected && bones.includes(state.edSelected)) bSel.value = state.edSelected;
    else if (bones.includes("arm_r")) bSel.value = "arm_r";
  }

  // Render visual event track with playhead + clickable pins
  const track = $("aeEventTrack");
  if (track) {
    const pins = draftEvents
      .map((ev, idx) => {
        const meta = KIND_META[ev.kind] || { tag: ev.kind, color: "#94a3b8" };
        const pct = Math.max(0, Math.min(100, Number(ev.norm_t || 0) * 100));
        return `<button type="button" class="ae-pin" data-ae-jump="${idx}" style="left:${pct.toFixed(1)}%;border-color:${meta.color};color:${meta.color};" title="${escapeHtml(meta.tag)} @ ${Number(ev.norm_t).toFixed(3)}">${meta.tag.split(" ")[0]}</button>`;
      })
      .join("");
    track.innerHTML = `<div class="ae-playhead" style="left:${(nt * 100).toFixed(1)}%"></div>${pins}`;
  }

  // Render editable event list
  const list = $("aeEventList");
  if (list) {
    if (!draftEvents.length) {
      list.innerHTML = `<div class="muted" style="font-size:11px;padding:6px;">当前动作暂无事件标记，点击上方按钮在当前帧标定。</div>`;
    } else {
      list.innerHTML = draftEvents
        .map((ev, idx) => {
          const meta = KIND_META[ev.kind] || { tag: ev.kind, color: "#94a3b8" };
          const detail = ev.sfx_id || ev.vfx_tag || (ev.strike_index != null ? `#${ev.strike_index}` : "");
          return `<div class="ed-row" style="gap:6px;align-items:center;">
            <span style="color:${meta.color};font-size:11px;min-width:82px;">${escapeHtml(meta.tag)}</span>
            <input type="number" class="mini-select ae-ev-t" data-ae-idx="${idx}" min="0" max="1" step="0.01" value="${Number(ev.norm_t || 0).toFixed(3)}" style="width:62px;">
            <span class="muted" style="font-size:11px;flex:1;overflow:hidden;text-overflow:ellipsis;">${escapeHtml(detail)}</span>
            <button type="button" class="btn small secondary" data-ae-del="${idx}" style="padding:1px 6px;">✕</button>
          </div>`;
        })
        .join("");
    }
  }
  syncKeyframeSlidersFromBlueprint();
  refreshAnimOverlay3D();
}

function syncKeyframeSlidersFromBlueprint() {
  const clipName = getActiveClipName();
  const fi = String(state.wbEngine ? state.wbEngine.frameIdx : 0);
  const bone = $("aeBoneSelect")?.value || "";
  const kf = state.wbBp?.anim_overrides?.[clipName]?.keyframes?.[fi]?.[bone] || {};
  const rot = kf.rot || [0, 0, 0];
  const pos = kf.pos || [0, 0, 0];
  const setPair = (s, v, val, suf = "") => {
    if ($(s)) $(s).value = val;
    if ($(v)) $(v).textContent = `${Number(val).toFixed(suf === "°" ? 0 : 2)}${suf}`;
  };
  setPair("aeRx", "aeValRx", rot[0] || 0, "°");
  setPair("aeRy", "aeValRy", rot[1] || 0, "°");
  setPair("aeRz", "aeValRz", rot[2] || 0, "°");
  setPair("aePx", "aeValPx", pos[0] || 0);
  setPair("aePy", "aeValPy", pos[1] || 0);
  setPair("aePz", "aeValPz", pos[2] || 0);
}

async function mutateAnim(payload, ctx, okMsg) {
  try {
    const res = await api("/api/mutate", {
      method: "POST",
      body: JSON.stringify({ yaml: $("wbYamlEditor").value, ...payload }),
    });
    if (res.yaml) {
      $("wbYamlEditor").value = res.yaml;
      ctx.pushUndoSnapshot(res.yaml);
    }
    if (res.blueprint) state.wbBp = res.blueprint;
    if (res.ir) ctx.applyCompiledIR(res.ir, true);
    renderAnimEventsPanel(true);
    $("wbStatus").textContent = okMsg;
    toast(okMsg);
  } catch (e) {
    toast("动画覆写失败: " + e.message, true);
  }
}

export function bindWorkbenchAnimEvents(ctx) {
  const stepFrame = (delta) => {
    const clip = getActiveClip();
    if (!state.wbEngine || !clip) return;
    state.wbEngine.playing = false;
    $("wbBtnPlay").textContent = "▶ 播放";
    const total = Math.max(1, clip.frames || 1);
    state.wbEngine.frameIdx = (state.wbEngine.frameIdx + delta + total) % total;
    $("wbFrameRange").value = state.wbEngine.frameIdx;
    $("wbFrameLabel").textContent = `${state.wbEngine.frameIdx + 1} / ${total}`;
    renderAnimEventsPanel(false);
  };

  $("aeBtnPrev")?.addEventListener("click", () => stepFrame(-1));
  $("aeBtnNext")?.addEventListener("click", () => stepFrame(1));
  $("aeShowOverlay")?.addEventListener("change", refreshAnimOverlay3D);
  $("aeBoneSelect")?.addEventListener("change", syncKeyframeSlidersFromBlueprint);

  const pushEv = (ev) => {
    draftEvents.push(ev);
    draftEvents.sort((a, b) => Number(a.norm_t) - Number(b.norm_t));
    renderAnimEventsPanel(false);
  };
  $("aeAddHit")?.addEventListener("click", () => {
    const strikes = draftEvents.filter((e) => e.kind === "hit_frame").length;
    pushEv({ kind: "hit_frame", norm_t: Number(currentNormT().toFixed(4)), strike_index: strikes });
  });
  $("aeAddTrailS")?.addEventListener("click", () =>
    pushEv({ kind: "weapon_trail_start", norm_t: Number(currentNormT().toFixed(4)) })
  );
  $("aeAddTrailE")?.addEventListener("click", () =>
    pushEv({ kind: "weapon_trail_end", norm_t: Number(currentNormT().toFixed(4)) })
  );
  $("aeAddSfx")?.addEventListener("click", () => {
    const sfx_id = ($("aeCueParam")?.value || "").trim() || "sfx_hit_impact";
    pushEv({ kind: "sfx_cue", norm_t: Number(currentNormT().toFixed(4)), sfx_id });
  });
  $("aeAddVfx")?.addEventListener("click", () => {
    const vfx_tag = ($("aeCueParam")?.value || "").trim() || "impact";
    pushEv({ kind: "vfx_cue", norm_t: Number(currentNormT().toFixed(4)), vfx_tag });
  });

  $("aeEventTrack")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-ae-jump]");
    const clip = getActiveClip();
    if (!btn || !clip || !state.wbEngine) return;
    const ev = draftEvents[Number(btn.dataset.aeJump)];
    if (!ev) return;
    state.wbEngine.playing = false;
    $("wbBtnPlay").textContent = "▶ 播放";
    state.wbEngine.frameIdx = Math.round(Number(ev.norm_t || 0) * Math.max(0, clip.frames - 1));
    $("wbFrameRange").value = state.wbEngine.frameIdx;
    renderAnimEventsPanel(false);
  });

  $("aeEventList")?.addEventListener("change", (e) => {
    if (!e.target.classList.contains("ae-ev-t")) return;
    const idx = Number(e.target.dataset.aeIdx);
    if (draftEvents[idx]) {
      draftEvents[idx].norm_t = Math.max(0, Math.min(1, Number(e.target.value) || 0));
      draftEvents.sort((a, b) => Number(a.norm_t) - Number(b.norm_t));
      renderAnimEventsPanel(false);
    }
  });
  $("aeEventList")?.addEventListener("click", (e) => {
    const del = e.target.closest("[data-ae-del]");
    if (!del) return;
    draftEvents.splice(Number(del.dataset.aeDel), 1);
    renderAnimEventsPanel(false);
  });

  $("aeSaveEvents")?.addEventListener("click", () => {
    const clip = getActiveClipName();
    mutateAnim({ action: "set_anim_events", clip, events: draftEvents }, ctx, `✓ 已写回动作 '${clip}' 的 ${draftEvents.length} 个事件帧`);
  });

  for (const [id, lbl, suf] of [
    ["aeRx", "aeValRx", "°"], ["aeRy", "aeValRy", "°"], ["aeRz", "aeValRz", "°"],
    ["aePx", "aeValPx", ""], ["aePy", "aeValPy", ""], ["aePz", "aeValPz", ""],
  ]) {
    $(id)?.addEventListener("input", () => {
      if ($(lbl)) $(lbl).textContent = `${Number($(id).value).toFixed(suf === "°" ? 0 : 2)}${suf}`;
    });
  }

  $("aeApplyKf")?.addEventListener("click", () => {
    const clip = getActiveClipName();
    const bone = $("aeBoneSelect")?.value;
    const frame = state.wbEngine ? state.wbEngine.frameIdx : 0;
    if (!bone) return;
    const edit = {
      rot: [Number($("aeRx").value), Number($("aeRy").value), Number($("aeRz").value)],
      pos: [Number($("aePx").value), Number($("aePy").value), Number($("aePz").value)],
      scale: [1, 1, 1],
    };
    mutateAnim(
      { action: "set_anim_keyframe", clip, frame, bone, edit, mirror: Boolean($("aeKfMirror")?.checked) },
      ctx,
      `✓ 已写回 '${clip}' 第 ${frame + 1} 帧骨骼 '${bone}' 姿态覆写`
    );
  });

  $("aeResetClip")?.addEventListener("click", () => {
    const clip = getActiveClipName();
    mutateAnim({ action: "reset_anim_overrides", clip }, ctx, `↺ 已重置动作 '${clip}' 关键帧/事件覆写`);
  });
}
