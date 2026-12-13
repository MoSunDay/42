/**
 * Pure functional factory for the XianForge WebGL2 Toon + Ink-Outline 3D Renderer.
 * Handles FK skeletal pose evaluation, animation cross-fade blending, combo playback,
 * and the main requestAnimationFrame loop.
 */

import { Mat4 } from "./math.js";
import { TOON_VS, TOON_FS, LINE_VS, LINE_FS, linkProgram } from "./shaders.js";
import { buildGrid, buildGizmoBuf, buildOverlayBuf, disposeGpuParts, uploadIrParts } from "./buffers.js";
import { setupCanvasControls } from "./controls.js";
import {
  resizeCanvasToDisplaySize,
  renderEngineScene,
  exportEngineSpriteSheet,
} from "./renderer.js";

export function lerpPoseMaps(pa, pb, t) {
  const out = {};
  const keys = new Set([...Object.keys(pa || {}), ...Object.keys(pb || {})]);
  const id = { pos: [0, 0, 0], rot: [0, 0, 0], scale: [1, 1, 1] };
  for (const k of keys) {
    const a = (pa && pa[k]) || id;
    const b = (pb && pb[k]) || id;
    const isFace = k.startsWith("face_");
    out[k] = {
      pos: [
        a.pos[0] + (b.pos[0] - a.pos[0]) * t,
        a.pos[1] + (b.pos[1] - a.pos[1]) * t,
        a.pos[2] + (b.pos[2] - a.pos[2]) * t,
      ],
      rot: [
        a.rot[0] + (b.rot[0] - a.rot[0]) * t,
        a.rot[1] + (b.rot[1] - a.rot[1]) * t,
        a.rot[2] + (b.rot[2] - a.rot[2]) * t,
      ],
      scale: isFace
        ? t < 0.35
          ? [...a.scale]
          : [...b.scale]
        : [
            a.scale[0] + (b.scale[0] - a.scale[0]) * t,
            a.scale[1] + (b.scale[1] - a.scale[1]) * t,
            a.scale[2] + (b.scale[2] - a.scale[2]) * t,
          ],
    };
  }
  return out;
}

export function sampleRawPose(clip, frameIdx, subAlpha = 0) {
  if (!clip || !clip.frame_poses || !clip.frame_poses.length) return {};
  const n = clip.frame_poses.length;
  const isLoop = clip.loop !== false;
  const a = frameIdx % n;
  const b = isLoop ? (a + 1) % n : Math.min(a + 1, n - 1);
  const pa = clip.frame_poses[a] || {};
  if (a === b || subAlpha <= 1e-4) return pa;
  const pb = clip.frame_poses[b] || {};
  return lerpPoseMaps(pa, pb, subAlpha);
}

export function evalBones(engine, discreteOnly = false) {
  const ir = engine.ir;
  const clip = (ir.animations || {})[engine.animName];
  let pose = {};
  let phase = 0;
  if (clip && clip.frame_poses && clip.frame_poses.length) {
    const n = clip.frame_poses.length;
    const idx = engine.frameIdx % n;
    const step = 1 / Math.max(1, clip.fps || 8);
    const subAlpha =
      !discreteOnly && engine.playing && n > 1
        ? Math.min(1, Math.max(0, engine._animAccum / step))
        : 0;
    pose = sampleRawPose(clip, idx, subAlpha);
    phase = (idx + subAlpha) / Math.max(1, n);
  }
  if (
    !discreteOnly &&
    engine._blendFromPose &&
    engine._blendDur > 1e-4 &&
    engine._blendTime < engine._blendDur
  ) {
    const u = Math.min(1, Math.max(0, engine._blendTime / engine._blendDur));
    const sw = u * u * (3 - 2 * u);
    pose = lerpPoseMaps(engine._blendFromPose, pose, sw);
  }
  const world = {};
  const resolve = (name) => {
    if (world[name]) return world[name];
    const b = ir.bones[name];
    if (!b) return Mat4.identity();
    const dp = pose[name] || { pos: [0, 0, 0], rot: [0, 0, 0], scale: [1, 1, 1] };
    const rs = b.rest_scale || [1, 1, 1];
    const pos = [b.pivot[0] + dp.pos[0], b.pivot[1] + dp.pos[1], b.pivot[2] + dp.pos[2]];
    const rot = [b.rest_rot[0] + dp.rot[0], b.rest_rot[1] + dp.rot[1], b.rest_rot[2] + dp.rot[2]];
    const scl = [rs[0] * dp.scale[0], rs[1] * dp.scale[1], rs[2] * dp.scale[2]];
    const local = Mat4.trs(pos, rot, scl);
    const m = b.parent && ir.bones[b.parent] ? Mat4.multiply(resolve(b.parent), local) : local;
    world[name] = m;
    return m;
  };
  const hiddenBones = new Set();
  for (const [bn, dp] of Object.entries(pose)) {
    if (
      dp &&
      dp.scale &&
      Math.abs(dp.scale[0]) < 1e-4 &&
      Math.abs(dp.scale[1]) < 1e-4 &&
      Math.abs(dp.scale[2]) < 1e-4
    ) {
      hiddenBones.add(bn);
    }
  }
  for (const bn of ir.bone_order || []) resolve(bn);
  return { world, phase, hiddenBones };
}

function stepAnimation(engine, dt) {
  if (engine._blendFromPose && engine._blendDur > 0) {
    engine._blendTime += dt;
    if (engine._blendTime >= engine._blendDur) {
      engine._blendFromPose = null;
      engine._blendDur = 0;
    }
  }
  if (!engine.ir || !engine.playing) return;
  const clip = (engine.ir.animations || {})[engine.animName];
  if (!clip || clip.frames <= 1) return;

  const isLoop = clip.loop !== false;
  const step = 1 / Math.max(1, clip.fps || 8);
  const inCombo = engine.comboQueue.length > 0;
  const advanceCombo = () => {
    engine.comboIdx = (engine.comboIdx + 1) % engine.comboQueue.length;
    const next = engine.comboQueue[engine.comboIdx];
    const dur = engine.animName === "dead" && next === "revive" ? 0.06 : 0.14;
    engine.setAnimSmooth(next, dur);
    if (engine.onComboChange) engine.onComboChange(engine.comboQueue, engine.comboIdx);
    if (engine.onFrameChange) engine.onFrameChange(0, (engine.ir.animations[next] || {}).frames || 1);
  };

  if (!isLoop && engine.frameIdx >= clip.frames - 1) {
    if (inCombo) {
      engine._animAccum += dt;
      const hold = engine.animName === "dead" ? 0.55 : engine.animName === "victory" ? 0.65 : 0.08;
      if (engine._animAccum >= hold) advanceCombo();
    } else if (engine.animName === "dead") {
      // Hold the knocked-down resting pose cleanly on the final frame.
      engine._animAccum = 0;
      engine.frameIdx = clip.frames - 1;
    } else {
      // Brief beat at the end of combat clips before replaying in studio preview.
      engine._animAccum += dt;
      if (engine._animAccum >= 0.48) {
        engine._animAccum = 0;
        engine.frameIdx = 0;
        if (engine.onFrameChange) engine.onFrameChange(engine.frameIdx, clip.frames);
      }
    }
  } else {
    engine._animAccum += dt;
    if (engine._animAccum >= step) {
      engine._animAccum %= step;
      if (inCombo && isLoop && engine.frameIdx + 1 >= clip.frames) {
        advanceCombo();
      } else {
        engine.frameIdx = isLoop
          ? (engine.frameIdx + 1) % clip.frames
          : Math.min(engine.frameIdx + 1, clip.frames - 1);
        if (engine.onFrameChange) engine.onFrameChange(engine.frameIdx, clip.frames);
      }
    }
  }
}

export function createXianWebGLEngine(canvas, opts = {}) {
  const gl = canvas.getContext("webgl2", {
    antialias: true,
    alpha: true,
    preserveDrawingBuffer: true,
    ...opts,
  });
  if (!gl) throw new Error("WebGL2 is not supported in this browser");

  const engine = {
    canvas,
    gl,
    program: linkProgram(gl, TOON_VS, TOON_FS),
    lineProgram: linkProgram(gl, LINE_VS, LINE_FS),
    gridVao: buildGrid(gl),
    gizmoVao: buildGizmoBuf(gl),
    overlayVao: buildOverlayBuf(gl),
    animOverlay: null,
    ir: null,
    gpuParts: [],
    yawDeg: 35,
    pitchDeg: 28,
    zoom: 1.0,
    orthoMode: true,
    showGrid: true,
    showOutline: true,
    selectedPart: null,
    selectedBone: null,
    gizmoMode: "move", // "move" | "scale"
    onPickPart: null,
    onGizmoDrag: null,
    onFrameChange: null,
    onComboChange: null,
    onTickFrame: null,
    enableBloom: false,
    bloomIntensity: 0.72,
    bloomThreshold: 0.74,
    bloomPipeline: null,
    stageActors: [],
    vfxTransform: null,
    cameraFx: null,
    _gizmoOrigin: null,
    _gizmoScreen: null,
    _activeAxis: null,
    _lastProj: null,
    _lastView: null,
    animName: "idle",
    frameIdx: 0,
    playing: true,
    playbackSpeed: 1.0,
    _lastTime: 0,
    _animAccum: 0,
    _blendFromPose: null,
    _blendTime: 0,
    _blendDur: 0,
    comboQueue: [],
    comboIdx: 0,
  };

  engine.resizeToDisplaySize = () => resizeCanvasToDisplaySize(engine.canvas);

  engine.renderScene = (renderOpts = {}) => renderEngineScene(engine, evalBones, renderOpts);

  engine.pickPartAt = (clientX, clientY) => {
    if (!engine.ir || !engine.gpuParts.length) return null;
    const rect = engine.canvas.getBoundingClientRect();
    const dpr = engine.canvas.width / Math.max(1, rect.width);
    const px = Math.floor((clientX - rect.left) * dpr);
    const py = Math.floor(engine.canvas.height - 1 - (clientY - rect.top) * dpr);
    if (px < 0 || py < 0 || px >= engine.canvas.width || py >= engine.canvas.height) return null;
    const picked = engine.renderScene({ pickPixel: [px, py] });
    engine.renderScene();
    return picked;
  };

  engine.evalActorBones = (actor, discreteOnly = false) =>
    evalBones(
      {
        ir: actor.ir,
        animName: actor.animName || "idle",
        frameIdx: actor.frameIdx || 0,
        playing: Boolean(actor.playing),
        _animAccum: actor._animAccum || 0,
        _blendFromPose: null,
        _blendDur: 0,
        _blendTime: 0,
      },
      discreteOnly
    );

  engine.clearStageActors = () => {
    for (const a of engine.stageActors || []) {
      if (a && a.gpuParts) disposeGpuParts(engine.gl, a.gpuParts);
    }
    engine.stageActors = [];
  };

  engine.setStageActors = (specs) => {
    engine.clearStageActors();
    engine.stageActors = (specs || [])
      .filter((s) => s && s.ir)
      .map((s) => ({
        id: s.id || "actor",
        role: s.role || "target",
        ir: s.ir,
        gpuParts: uploadIrParts(engine.gl, s.ir),
        animName: s.animName || "idle",
        frameIdx: s.frameIdx || 0,
        playing: false,
        _animAccum: 0,
        pos: s.pos ? [...s.pos] : [0, 0, 0],
        yawDeg: s.yawDeg || 0,
        scale: s.scale ? [...s.scale] : [1, 1, 1],
        hitFlash: 0,
        hitFlashColor: [1.0, 0.96, 0.85],
        visible: true,
      }));
  };

  engine.loadIR = (ir) => {
    disposeGpuParts(engine.gl, engine.gpuParts);
    engine.ir = ir;
    engine.gpuParts = uploadIrParts(engine.gl, ir);
    const animKeys = Object.keys(ir.animations || {});
    if (!animKeys.includes(engine.animName)) {
      engine.animName = animKeys[0] || "idle";
      engine.frameIdx = 0;
    }
  };

  engine.setAnimSmooth = (nextAnim, durSec = 0.14) => {
    if (!engine.ir || !engine.ir.animations || !engine.ir.animations[nextAnim]) return;
    if (engine.animName !== nextAnim) {
      const curClip = engine.ir.animations[engine.animName];
      const step = 1 / Math.max(1, (curClip && curClip.fps) || 8);
      const alpha = engine.playing ? Math.min(1, engine._animAccum / step) : 0;
      engine._blendFromPose = sampleRawPose(curClip, engine.frameIdx, alpha);
      engine._blendTime = 0;
      engine._blendDur = Math.max(0.05, durSec);
      engine.animName = nextAnim;
    }
    engine.frameIdx = 0;
    engine._animAccum = 0;
    engine.playing = true;
  };

  engine.playCombo = (seq) => {
    if (!engine.ir || !engine.ir.animations) return [];
    const avail = Object.keys(engine.ir.animations);
    const filtered = (seq || []).filter((n) => avail.includes(n));
    if (!filtered.length) return [];
    engine.comboQueue = filtered;
    engine.comboIdx = 0;
    engine.setAnimSmooth(filtered[0], 0.12);
    if (engine.onComboChange) engine.onComboChange(engine.comboQueue, engine.comboIdx);
    return filtered;
  };

  engine.stopCombo = () => {
    engine.comboQueue = [];
    engine.comboIdx = 0;
    if (engine.onComboChange) engine.onComboChange([], -1);
  };

  engine.exportWebGLSpriteSheet = (frameSize = 128, dirs = 8) =>
    exportEngineSpriteSheet(engine, engine.renderScene, frameSize, dirs);

  const loop = (ts) => {
    const rawDt = (ts - engine._lastTime) / 1000;
    const dt = Math.max(0, Math.min(0.1, rawDt)) * (Number(engine.playbackSpeed) || 1.0);
    engine._lastTime = ts;
    if (typeof engine.onTickFrame === "function") {
      engine.onTickFrame(dt, Math.max(0, Math.min(0.1, rawDt)));
    }
    stepAnimation(engine, dt);
    resizeCanvasToDisplaySize(engine.canvas);
    engine.renderScene();
    requestAnimationFrame(loop);
  };

  setupCanvasControls(engine);
  loop(0);
  return engine;
}
