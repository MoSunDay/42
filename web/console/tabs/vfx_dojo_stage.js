/**
 * Pure-functional Dual-Actor Motion Dojo Stage Evaluator & 3-Beat Audio Sync (zero JS `class`).
 * Evaluates 4-phase choreography (`Windup -> Approach/Travel -> Impact -> Recovery/Afterglow`),
 * local Hitstop freeze, directional camera recoil, target hit-flash + squash, and 1v1/1v5 stagger.
 */

export const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const easeOutCubic = (u) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
const easeInOutQuad = (u) => (u < 0.5 ? 2 * u * u : 1 - Math.pow(-2 * u + 2, 2) / 2);

export const CASTER_HOME = [-1.45, 0, 0.72];
export const TARGET_1V1 = [[1.35, 0, -0.62]];
export const TARGET_1V5 = [
  [1.35, 0, -0.62],
  [0.75, 0, -1.48],
  [1.92, 0, -1.25],
  [1.05, 0, 0.32],
  [2.05, 0, 0.12],
];

export const isMeleeSkillSpec = (spec) => {
  const id = (spec && (spec.skill_id || spec.id)) || "";
  return id.includes("triple") || id.includes("pierce") || id.includes("antiheal") || id.includes("dragon");
};

export const computeDojoTimelineBounds = (spec) => {
  const s = spec || {};
  const windup = clamp(Number(s.anticipation_sec) || 0.24, 0.08, 1.2);
  const travel = clamp(Number(s.travel_sec) || 0.26, 0.08, 1.2);
  const impact = clamp(Number(s.impact_sec) || 0.42, 0.14, 1.5);
  const afterglow = clamp(Number(s.afterglow_sec) || 0.44, 0.12, 1.5);
  const totalSec = windup + travel + impact + afterglow;
  const hitOffset = clamp(Number(s.hit_frame_offset_sec) || 0, -0.18, 0.22);
  const hitTimeSec = clamp(windup + travel + hitOffset, 0.05, totalSec - 0.08);
  const hitstopSec = clamp((Number(s.hitstop_ms) || 36) / 1000, 0, 0.14);
  return {
    windup,
    travel,
    impact,
    afterglow,
    t1: windup,
    t2: windup + travel,
    t3: windup + travel + impact,
    totalSec,
    hitTimeSec,
    hitstopSec,
  };
};

export const createDojoAudioSync = () => {
  let ctx = null;
  const bufCache = new Map();
  const inflight = new Map();

  const ensureCtx = () => {
    if (!ctx && typeof window !== "undefined") {
      const Ctor = window.AudioContext || window.webkitAudioContext;
      if (Ctor) ctx = new Ctor();
    }
    if (ctx && ctx.state === "suspended") ctx.resume?.().catch(() => {});
    return ctx;
  };

  const loadBuffer = async (sfxId) => {
    if (!sfxId) return null;
    if (bufCache.has(sfxId)) return bufCache.get(sfxId);
    if (inflight.has(sfxId)) return inflight.get(sfxId);
    const audioCtx = ensureCtx();
    if (!audioCtx) return null;
    const p = fetch(`/api/audio/wav/${encodeURIComponent(sfxId)}`)
      .then((r) => (r.ok ? r.arrayBuffer() : null))
      .then((ab) => (ab ? audioCtx.decodeAudioData(ab.slice(0)) : null))
      .then((decoded) => {
        if (decoded) bufCache.set(sfxId, decoded);
        inflight.delete(sfxId);
        return decoded;
      })
      .catch(() => {
        inflight.delete(sfxId);
        return null;
      });
    inflight.set(sfxId, p);
    return p;
  };

  const playSfx = async (sfxId, gainVal = 0.85) => {
    if (!sfxId) return;
    const audioCtx = ensureCtx();
    if (!audioCtx) return;
    const abuf = await loadBuffer(sfxId);
    if (!abuf) return;
    const src = audioCtx.createBufferSource();
    src.buffer = abuf;
    const g = audioCtx.createGain();
    g.gain.value = gainVal;
    src.connect(g);
    g.connect(audioCtx.destination);
    src.start(0);
  };

  const prewarm = (ids) => {
    for (const id of ids || []) {
      if (id) loadBuffer(id);
    }
  };

  return Object.freeze({ playSfx, prewarm });
};

const pickClip = (ir, candidates) => {
  const anims = (ir && ir.animations) || {};
  for (const c of candidates) {
    if (anims[c]) return c;
  }
  return Object.keys(anims)[0] || "idle";
};

const setActorPoseAtSec = (actor, clipName, localSec) => {
  const clip = actor?.ir?.animations?.[clipName];
  actor.animName = clipName;
  actor.playing = false;
  if (!clip || !clip.frames) {
    actor.frameIdx = 0;
    actor._animAccum = 0;
    return;
  }
  const fps = Math.max(1, clip.fps || 12);
  const fFloat = Math.max(0, localSec * fps);
  const isLoop = clip.loop !== false;
  const idx = isLoop ? Math.floor(fFloat) % clip.frames : Math.min(clip.frames - 1, Math.floor(fFloat));
  actor.frameIdx = idx;
  actor._animAccum = (fFloat - Math.floor(fFloat)) / fps;
};

export const applyDojoFrameToEngine = (eng, spec, formation, tSec) => {
  const b = computeDojoTimelineBounds(spec);
  const t = clamp(tSec, 0, b.totalSec);
  const stageIdx = t < b.t1 ? 0 : t < b.t2 ? 1 : t < b.t3 ? 2 : 3;
  const melee = isMeleeSkillSpec(spec);
  const targets = formation === "1v5" ? TARGET_1V5 : TARGET_1V1;
  const primaryTarget = targets[0];
  const hitAge = t - b.hitTimeSec;
  const inHitstop = hitAge >= 0 && hitAge < b.hitstopSec;

  const actors = eng.stageActors || [];
  const caster = actors.find((a) => a.role === "caster");
  const targetActors = actors.filter((a) => a.role === "target");

  if (caster) {
    const lungeTarget = [primaryTarget[0] - 0.72, 0, primaryTarget[2] + 0.34];
    const clk = inHitstop ? b.hitTimeSec : t;
    if (clk < b.t1) {
      caster.pos = [...CASTER_HOME];
      caster.yawDeg = 62;
      setActorPoseAtSec(caster, pickClip(caster.ir, melee ? ["attack", "cast"] : ["cast_channel", "cast_aoe", "cast"]), clk);
    } else if (clk < b.t2) {
      const u = easeOutCubic((clk - b.t1) / Math.max(0.01, b.travel));
      caster.pos = melee
        ? [CASTER_HOME[0] + (lungeTarget[0] - CASTER_HOME[0]) * u, Math.sin(Math.PI * u) * 0.28, CASTER_HOME[2] + (lungeTarget[2] - CASTER_HOME[2]) * u]
        : [...CASTER_HOME];
      caster.yawDeg = 62;
      setActorPoseAtSec(caster, pickClip(caster.ir, melee ? ["dash", "walk", "attack"] : ["cast_aoe", "cast"]), clk - b.t1);
    } else if (clk < b.t3) {
      caster.pos = melee ? [...lungeTarget] : [...CASTER_HOME];
      caster.yawDeg = 62;
      setActorPoseAtSec(caster, pickClip(caster.ir, melee ? ["attack", "cast"] : ["cast_aoe", "cast"]), clk - b.t2 + 0.14);
    } else {
      const u = easeInOutQuad((clk - b.t3) / Math.max(0.01, b.afterglow));
      caster.pos = melee
        ? [lungeTarget[0] + (CASTER_HOME[0] - lungeTarget[0]) * u, Math.sin(Math.PI * u) * 0.16, lungeTarget[2] + (CASTER_HOME[2] - lungeTarget[2]) * u]
        : [...CASTER_HOME];
      caster.yawDeg = melee && u < 0.85 ? -118 : 62;
      setActorPoseAtSec(caster, pickClip(caster.ir, melee && u < 0.88 ? ["walk", "idle"] : ["idle"]), clk - b.t3);
    }
    caster.scale = [1, 1, 1];
    caster.hitFlash = 0;
  }

  targetActors.forEach((tgt, idx) => {
    const home = targets[idx] || primaryTarget;
    const localHit = t - (b.hitTimeSec + idx * 0.065);
    const tgtHitstop = localHit >= 0 && localHit < b.hitstopSec;
    if (localHit >= 0 && localHit < 0.42) {
      const recoilU = Math.exp(-localHit * 9.0);
      const vibe = tgtHitstop ? Math.sin(localHit * 280) * 0.04 : 0;
      tgt.pos = [home[0] + 0.24 * recoilU + vibe, 0, home[2] - 0.12 * recoilU];
      tgt.scale = [1 + 0.14 * recoilU, 1 - 0.12 * recoilU, 1 + 0.10 * recoilU];
      tgt.hitFlash = localHit < 0.09 ? 0.92 : Math.max(0, 0.55 * Math.exp(-(localHit - 0.09) * 10));
      tgt.hitFlashColor = localHit < 0.05 ? [1.0, 0.99, 0.94] : [1.0, 0.78, 0.28];
      setActorPoseAtSec(tgt, pickClip(tgt.ir, ["hit_heavy", "hit", "idle"]), tgtHitstop ? 0.04 : localHit);
    } else {
      tgt.pos = [...home];
      tgt.scale = [1, 1, 1];
      tgt.hitFlash = 0;
      setActorPoseAtSec(tgt, pickClip(tgt.ir, ["idle"]), t);
    }
    tgt.yawDeg = -118;
  });

  const baseScale = clamp(Number(spec.scale) || 1.0, 0.5, 2.2);
  const glowBoost = clamp(Number(spec.glow_intensity) || 1.25, 0.4, 2.5);
  let vfxPos = [...primaryTarget];
  let vfxScale = baseScale;
  let vfxOpacity = 1.0;
  if (stageIdx === 0) {
    const u = easeOutCubic(t / Math.max(0.01, b.windup));
    vfxPos = [CASTER_HOME[0], 0.15, CASTER_HOME[2]];
    vfxScale = baseScale * (0.45 + 0.40 * u);
    vfxOpacity = 0.65 + 0.35 * u;
  } else if (stageIdx === 1) {
    const u = easeOutCubic((t - b.t1) / Math.max(0.01, b.travel));
    vfxPos = [CASTER_HOME[0] + (primaryTarget[0] - CASTER_HOME[0]) * u, 0.25 + Math.sin(Math.PI * u) * 0.45, CASTER_HOME[2] + (primaryTarget[2] - CASTER_HOME[2]) * u];
    vfxScale = baseScale * (0.85 + 0.25 * u);
  } else if (stageIdx === 2) {
    const u = (t - b.t2) / Math.max(0.01, b.impact);
    vfxPos = [primaryTarget[0], 0.12, primaryTarget[2]];
    vfxScale = baseScale * (1.05 + 0.22 * Math.sin(Math.min(1, u) * Math.PI));
  } else {
    const u = (t - b.t3) / Math.max(0.01, b.afterglow);
    vfxPos = [primaryTarget[0], 0.18 + u * 0.22, primaryTarget[2]];
    vfxScale = baseScale * (1.08 + 0.15 * u);
    vfxOpacity = Math.max(0.05, 1.0 - u);
  }
  eng.vfxTransform = { pos: vfxPos, yawDeg: 62, scale: [vfxScale, vfxScale, vfxScale], glowBoost, opacityScale: vfxOpacity, visible: true };
  eng.bloomIntensity = clamp(0.42 + (glowBoost - 0.5) * 0.42, 0.2, 1.35);

  const clip = eng.ir?.animations?.play;
  if (clip && clip.frames > 1) {
    const norm = clamp((inHitstop ? b.hitTimeSec : t) / Math.max(0.05, b.totalSec), 0, 0.999);
    eng.animName = "play";
    eng.playing = false;
    eng.frameIdx = Math.min(clip.frames - 1, Math.floor(norm * clip.frames));
  }

  const shakeAmp = clamp(Number(spec.shake_amp) || 0.08, 0, 0.25);
  let shakeOffset = [0, 0, 0];
  let zoomPunch = 0;
  let rollDeg = 0;
  let impactFlash = 0;
  let chromatic = 0;
  if (hitAge >= 0 && hitAge < 0.34) {
    const decay = Math.exp(-hitAge * 12.0);
    const amp = shakeAmp * 1.8 * decay;
    shakeOffset = [Math.sin(hitAge * 135) * amp, Math.cos(hitAge * 170) * amp * 0.65, -Math.sin(hitAge * 110) * amp * 0.4];
    zoomPunch = Math.min(0.12, (Number(spec.zoom_punch_pct) || 0.06) * Math.exp(-hitAge * 9.0));
    rollDeg = (Number(spec.camera_roll_deg) || 1.4) * Math.sin(hitAge * 26) * decay;
    impactFlash = hitAge < 0.045 ? (1.0 - hitAge / 0.045) * 0.9 : 0;
    chromatic = hitAge < 0.11 ? (1.0 - hitAge / 0.11) * (0.4 + shakeAmp * 4.0) : 0;
  }
  eng.cameraFx = { shakeOffset, zoomPunch, rollDeg, impactFlash, chromatic };
  return { t, bounds: b, stageIdx, inHitstop };
};
