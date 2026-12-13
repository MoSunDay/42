/**
 * Multi-pass WebGL2 scene renderer: ground grid, color-ID picking, inverted-hull
 * ink outline, cel-shaded opaque/translucent meshes, interactive 3D axis gizmo,
 * and direct transparent PNG sprite-sheet exporter.
 */

import { Mat4, projectToCss } from "./math.js";
import { createKawaseBloomPipeline } from "./bloom.js";

const SHADER_MAP = { cloth: 0, skin: 1, hair: 2, metal: 3, jade: 4, vfx: 5 };

const isAdditiveMaterial = (m) =>
  Boolean(m && (m.blend === "additive" || m.unlit || m.shader === "vfx" || (m.emissive || 0) >= 0.55));

const composeRootMatrix = (xform) => {
  if (!xform) return null;
  const pos = xform.pos || [0, 0, 0];
  const rot = [0, xform.yawDeg || 0, 0];
  const scl = Array.isArray(xform.scale) ? xform.scale : [xform.scale || 1, xform.scale || 1, xform.scale || 1];
  return Mat4.trs(pos, rot, scl);
};

export function resizeCanvasToDisplaySize(canvas) {
  const rect = canvas.getBoundingClientRect();
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const tw = Math.max(100, Math.round(rect.width * dpr));
  const th = Math.max(100, Math.round(rect.height * dpr));
  if (canvas.width !== tw || canvas.height !== th) {
    canvas.width = tw;
    canvas.height = th;
  }
}

function drawPart(gl, engine, world, gp, outlinePass, pickId, transparentBg, pickPixel, opts = {}) {
  const prog = engine.program;
  const m = gp.part.material;
  const boneMat = world[gp.part.bone] || Mat4.identity();
  const modelMat = opts.rootMat ? Mat4.multiply(opts.rootMat, boneMat) : boneMat;
  gl.uniformMatrix4fv(gl.getUniformLocation(prog, "uModel"), false, modelMat);
  gl.uniform1f(gl.getUniformLocation(prog, "uMetallic"), m.metallic);
  gl.uniform1f(gl.getUniformLocation(prog, "uRoughness"), m.roughness);
  gl.uniform1f(gl.getUniformLocation(prog, "uEmissive"), m.emissive);
  const opScale = opts.opacityScale !== undefined ? opts.opacityScale : 1.0;
  gl.uniform1f(gl.getUniformLocation(prog, "uOpacity"), Math.max(0, Math.min(1, m.opacity * opScale)));
  gl.uniform1f(gl.getUniformLocation(prog, "uHitFlash"), opts.hitFlash || 0.0);
  const fc = opts.hitFlashColor || [1.0, 0.96, 0.85];
  gl.uniform3f(gl.getUniformLocation(prog, "uHitFlashColor"), fc[0], fc[1], fc[2]);
  gl.uniform1f(gl.getUniformLocation(prog, "uGlowBoost"), opts.glowBoost !== undefined ? opts.glowBoost : 1.0);

  const shType = m.unlit ? 5 : (SHADER_MAP[m.shader] ?? (m.metallic > 0.42 ? 3 : 0));
  gl.uniform1i(gl.getUniformLocation(prog, "uUnlit"), m.unlit ? 1 : 0);
  gl.uniform1i(gl.getUniformLocation(prog, "uShaderType"), shType);
  gl.uniform1i(gl.getUniformLocation(prog, "uOutlinePass"), outlinePass ? 1 : 0);

  const isSel =
    !transparentBg &&
    !pickPixel &&
    ((engine.selectedPart && gp.part.name === engine.selectedPart) ||
      (engine.selectedBone && gp.part.bone === engine.selectedBone));
  gl.uniform1f(gl.getUniformLocation(prog, "uSelected"), isSel ? 1.0 : 0.0);
  gl.uniform1f(
    gl.getUniformLocation(prog, "uOutlineExpand"),
    outlinePass ? (isSel ? 0.015 : 0.0095) : 0.0
  );
  gl.uniform1i(gl.getUniformLocation(prog, "uPickMode"), pickId > 0 ? 1 : 0);
  if (pickId > 0) {
    const r = (pickId & 255) / 255;
    const g = ((pickId >> 8) & 255) / 255;
    const b = ((pickId >> 16) & 255) / 255;
    gl.uniform3f(gl.getUniformLocation(prog, "uPickColor"), r, g, b);
  }

  if (outlinePass) {
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.FRONT);
  } else if (m.double_sided) {
    gl.disable(gl.CULL_FACE);
  } else {
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
  }

  gl.bindVertexArray(gp.vao);
  gl.drawElements(gl.TRIANGLES, gp.count, gl.UNSIGNED_INT, 0);
}

function computeGizmoOrigin(engine, visibleParts, world) {
  if (engine.selectedPart) {
    const gp = visibleParts.find((g) => g.part.name === engine.selectedPart);
    if (gp && gp.part.vertices.length >= 3) {
      const v = gp.part.vertices;
      let mnx = Infinity;
      let mny = Infinity;
      let mnz = Infinity;
      let mxx = -Infinity;
      let mxy = -Infinity;
      let mxz = -Infinity;
      for (let i = 0; i < v.length; i += 3) {
        if (v[i] < mnx) mnx = v[i];
        if (v[i] > mxx) mxx = v[i];
        if (v[i + 1] < mny) mny = v[i + 1];
        if (v[i + 1] > mxy) mxy = v[i + 1];
        if (v[i + 2] < mnz) mnz = v[i + 2];
        if (v[i + 2] > mxz) mxz = v[i + 2];
      }
      const lx = (mnx + mxx) * 0.5;
      const ly = (mny + mxy) * 0.5;
      const lz = (mnz + mxz) * 0.5;
      const wm = world[gp.part.bone] || Mat4.identity();
      return [
        wm[0] * lx + wm[4] * ly + wm[8] * lz + wm[12],
        wm[1] * lx + wm[5] * ly + wm[9] * lz + wm[13],
        wm[2] * lx + wm[6] * ly + wm[10] * lz + wm[14],
      ];
    }
  } else if (engine.selectedBone && world[engine.selectedBone]) {
    const wm = world[engine.selectedBone];
    return [wm[12], wm[13], wm[14]];
  }
  return null;
}

function drawGizmoOverlay(gl, engine, visibleParts, world, proj, view, baseExt) {
  const origin = computeGizmoOrigin(engine, visibleParts, world);
  if (!origin) {
    engine._gizmoScreen = null;
    return;
  }
  const glen = Math.max(0.22, baseExt * 0.28);
  const axes = [
    { key: "x", dir: [glen, 0, 0], col: engine._activeAxis === "x" ? [1, 0.9, 0.3, 1] : [0.98, 0.32, 0.32, 1] },
    { key: "y", dir: [0, glen, 0], col: engine._activeAxis === "y" ? [1, 0.9, 0.3, 1] : [0.24, 0.92, 0.45, 1] },
    { key: "z", dir: [0, 0, glen], col: engine._activeAxis === "z" ? [1, 0.9, 0.3, 1] : [0.30, 0.68, 1.0, 1] },
  ];
  engine._gizmoOrigin = origin;
  engine._gizmoScreen = {
    origin: projectToCss(engine.canvas, engine._lastProj, engine._lastView, origin),
    worldLen: glen,
  };
  gl.disable(gl.DEPTH_TEST);
  gl.useProgram(engine.lineProgram);
  gl.uniformMatrix4fv(gl.getUniformLocation(engine.lineProgram, "uProj"), false, proj);
  gl.uniformMatrix4fv(gl.getUniformLocation(engine.lineProgram, "uView"), false, view);
  gl.bindVertexArray(engine.gizmoVao.vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, engine.gizmoVao.vbo);
  for (const ax of axes) {
    const tip = [origin[0] + ax.dir[0], origin[1] + ax.dir[1], origin[2] + ax.dir[2]];
    engine._gizmoScreen[ax.key] = projectToCss(engine.canvas, engine._lastProj, engine._lastView, tip);
    // Main axis shaft + subtle V-arrowhead (3 line segments = 6 vertices)
    const h1 =
      ax.key === "y"
        ? [tip[0] - glen * 0.14, tip[1] - glen * 0.18, tip[2]]
        : [tip[0] - ax.dir[0] * 0.22, tip[1] + glen * 0.12, tip[2] - ax.dir[2] * 0.22];
    const h2 =
      ax.key === "y"
        ? [tip[0] + glen * 0.14, tip[1] - glen * 0.18, tip[2]]
        : [tip[0] - ax.dir[0] * 0.22, tip[1] - glen * 0.12, tip[2] - ax.dir[2] * 0.22];
    const pts = new Float32Array([
      origin[0], origin[1], origin[2], tip[0], tip[1], tip[2],
      tip[0], tip[1], tip[2], h1[0], h1[1], h1[2],
      tip[0], tip[1], tip[2], h2[0], h2[1], h2[2],
    ]);
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, pts);
    gl.uniform4f(gl.getUniformLocation(engine.lineProgram, "uColor"), ax.col[0], ax.col[1], ax.col[2], ax.col[3]);
    gl.drawArrays(gl.LINES, 0, 6);
  }
  gl.bindVertexArray(null);
  gl.enable(gl.DEPTH_TEST);
}

function drawAnimEventOverlay(gl, engine, proj, view) {
  const ov = engine.animOverlay;
  if (!ov || !ov.enabled || !engine.overlayVao) return;
  const trail = ov.trailPoints || [];
  const hit = ov.hitPoint || null;
  if (trail.length < 2 && !hit) return;

  gl.disable(gl.DEPTH_TEST);
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.SRC_ALPHA, gl.ONE);
  gl.useProgram(engine.lineProgram);
  gl.uniformMatrix4fv(gl.getUniformLocation(engine.lineProgram, "uProj"), false, proj);
  gl.uniformMatrix4fv(gl.getUniformLocation(engine.lineProgram, "uView"), false, view);
  gl.bindVertexArray(engine.overlayVao.vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, engine.overlayVao.vbo);

  if (trail.length >= 2) {
    const flat = new Float32Array(trail.length * 3);
    for (let i = 0; i < trail.length; i++) {
      flat[i * 3] = trail[i][0];
      flat[i * 3 + 1] = trail[i][1];
      flat[i * 3 + 2] = trail[i][2];
    }
    gl.bufferData(gl.ARRAY_BUFFER, flat, gl.DYNAMIC_DRAW);
    gl.uniform4f(gl.getUniformLocation(engine.lineProgram, "uColor"), 0.35, 0.92, 1.0, 0.95);
    gl.drawArrays(gl.LINE_STRIP, 0, trail.length);
  }

  if (hit) {
    const r = ov.hitActive ? 0.16 : 0.10;
    const [hx, hy, hz] = hit;
    const star = new Float32Array([
      hx - r, hy, hz, hx + r, hy, hz,
      hx, hy - r, hz, hx, hy + r, hz,
      hx, hy, hz - r, hx, hy, hz + r,
      hx - r * 0.7, hy - r * 0.7, hz, hx + r * 0.7, hy + r * 0.7, hz,
      hx - r * 0.7, hy + r * 0.7, hz, hx + r * 0.7, hy - r * 0.7, hz,
    ]);
    gl.bufferData(gl.ARRAY_BUFFER, star, gl.DYNAMIC_DRAW);
    if (ov.hitActive) {
      gl.uniform4f(gl.getUniformLocation(engine.lineProgram, "uColor"), 1.0, 0.92, 0.25, 1.0);
    } else {
      gl.uniform4f(gl.getUniformLocation(engine.lineProgram, "uColor"), 1.0, 0.55, 0.2, 0.82);
    }
    gl.drawArrays(gl.LINES, 0, 10);
  }

  gl.bindVertexArray(null);
  gl.disable(gl.BLEND);
  gl.enable(gl.DEPTH_TEST);
}

export function renderEngineScene(
  engine,
  evalBonesFn,
  { transparentBg = false, hideGrid = false, customYaw = null, customFrame = null, pickPixel = null } = {}
) {
  if (!transparentBg && !pickPixel) resizeCanvasToDisplaySize(engine.canvas);
  const gl = engine.gl;
  const w = engine.canvas.width;
  const h = engine.canvas.height;
  const useBloom = Boolean(engine.enableBloom && !transparentBg && !pickPixel);
  let bloomActive = false;
  if (useBloom) {
    if (!engine.bloomPipeline) engine.bloomPipeline = createKawaseBloomPipeline(gl);
    bloomActive = engine.bloomPipeline.beginScene(w, h);
  }
  if (!bloomActive) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, w, h);
  }
  if (pickPixel || transparentBg) {
    gl.clearColor(0, 0, 0, 0);
  } else {
    gl.clearColor(0.08, 0.10, 0.15, 1.0);
  }
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  if (!engine.ir && !(engine.stageActors && engine.stageActors.length)) {
    if (bloomActive) engine.bloomPipeline.endAndComposite(w, h, {});
    return null;
  }

  const prevFrame = engine.frameIdx;
  if (customFrame !== null) engine.frameIdx = customFrame;
  const yaw = ((customYaw !== null ? customYaw : engine.yawDeg) * Math.PI) / 180;
  const pitch = (engine.pitchDeg * Math.PI) / 180;

  const st = (engine.ir && engine.ir.stats) || {};
  const hasStageActors = Boolean(engine.stageActors && engine.stageActors.length > 0);
  const bmin = st.bounds_min || [-0.5, 0, -0.5];
  const bmax = st.bounds_max || [0.5, 1.3, 0.5];
  const hSpan = Math.max(0.6, bmax[1] - bmin[1]);
  const xSpan = Math.max(0.6, bmax[0] - bmin[0]);
  const zSpan = Math.max(0.6, bmax[2] - bmin[2]);
  const ty = hasStageActors
    ? 0.72
    : (engine.ir && (engine.ir.category === "item" || engine.ir.category === "vfx"))
      ? (bmin[1] + bmax[1]) * 0.5
      : Math.max(0.45, bmax[1] * 0.5);
  const camFx = engine.cameraFx || {};
  const shake = camFx.shakeOffset || [0, 0, 0];
  const rollRad = ((camFx.rollDeg || 0) * Math.PI) / 180;
  const zoomMul = Math.max(0.55, 1.0 - (camFx.zoomPunch || 0));
  const dist = hasStageActors ? 7.2 : 5.5;
  const cp = Math.cos(pitch);
  const eye = [
    dist * Math.sin(yaw) * cp + shake[0],
    ty + dist * Math.sin(pitch) + shake[1],
    dist * Math.cos(yaw) * cp + shake[2],
  ];
  const up = [Math.sin(rollRad), Math.cos(rollRad), 0];
  const view = Mat4.lookAt(eye, [shake[0] * 0.35, ty + shake[1] * 0.35, shake[2] * 0.35], up);
  const aspect = w / Math.max(1, h);
  const baseExt = hasStageActors
    ? 2.15
    : (engine.ir && engine.ir.category === "item")
      ? 0.72
      : Math.max(1.02, hSpan * 0.68, Math.max(xSpan, zSpan) * 0.65);
  const halfExt = baseExt * engine.zoom * zoomMul;
  const proj = engine.orthoMode
    ? Mat4.ortho(-halfExt * aspect, halfExt * aspect, -halfExt, halfExt, 0.1, 30.0)
    : Mat4.perspective(30 * engine.zoom * zoomMul, aspect, 0.1, 36.0);

  if (!transparentBg && !pickPixel) {
    engine._lastProj = proj;
    engine._lastView = view;
  }

  gl.enable(gl.DEPTH_TEST);

  // Optional ground reference grid
  if (engine.showGrid && !hideGrid && !pickPixel && (!engine.ir || engine.ir.category !== "item")) {
    gl.useProgram(engine.lineProgram);
    gl.uniformMatrix4fv(gl.getUniformLocation(engine.lineProgram, "uProj"), false, proj);
    gl.uniformMatrix4fv(gl.getUniformLocation(engine.lineProgram, "uView"), false, view);
    gl.uniform4f(gl.getUniformLocation(engine.lineProgram, "uColor"), 0.32, 0.38, 0.52, 0.45);
    gl.bindVertexArray(engine.gridVao.vao);
    gl.drawArrays(gl.LINES, 0, engine.gridVao.count);
  }

  gl.useProgram(engine.program);
  gl.uniformMatrix4fv(gl.getUniformLocation(engine.program, "uProj"), false, proj);
  gl.uniformMatrix4fv(gl.getUniformLocation(engine.program, "uView"), false, view);
  gl.uniform3f(gl.getUniformLocation(engine.program, "uOutlineColor"), 0.118, 0.094, 0.149);

  // Render Dual/Multi-Actor Dojo Stage Actors first (opaque + ink outline + hit flash + squash)
  if (hasStageActors && !pickPixel) {
    for (const actor of engine.stageActors) {
      if (!actor || actor.visible === false || !actor.ir || !actor.gpuParts?.length) continue;
      const aEval = engine.evalActorBones(actor, customFrame !== null);
      const aRoot = composeRootMatrix(actor);
      const aVis = actor.gpuParts.filter(({ part }) => {
        if (aEval.hiddenBones && aEval.hiddenBones.has(part.bone)) return false;
        if (part.visible_anims && !part.visible_anims.includes(actor.animName)) return false;
        if (part.visible_phase && (aEval.phase < part.visible_phase[0] || aEval.phase > part.visible_phase[1])) return false;
        return true;
      });
      const aOpaque = aVis.filter((g) => g.part.material.opacity >= 0.995);
      const aOpts = { rootMat: aRoot, hitFlash: actor.hitFlash || 0.0, hitFlashColor: actor.hitFlashColor };
      gl.disable(gl.BLEND);
      for (const gp of aOpaque) {
        if (gp.part.material.outline) drawPart(gl, engine, aEval.world, gp, true, 0, transparentBg, null, aOpts);
      }
      for (const gp of aOpaque) {
        drawPart(gl, engine, aEval.world, gp, false, 0, transparentBg, null, aOpts);
      }
    }
  }

  const vfxVisible = !engine.vfxTransform || engine.vfxTransform.visible !== false;
  const { world, phase, hiddenBones } = engine.ir
    ? evalBonesFn(engine, customFrame !== null)
    : { world: {}, phase: 0, hiddenBones: new Set() };
  const visibleParts = engine.ir && vfxVisible
    ? engine.gpuParts.filter(({ part }) => {
        if (hiddenBones && hiddenBones.has(part.bone)) return false;
        if (part.visible_anims && !part.visible_anims.includes(engine.animName)) return false;
        if (part.visible_phase && (phase < part.visible_phase[0] || phase > part.visible_phase[1])) return false;
        return true;
      })
    : [];

  if (pickPixel) {
    gl.disable(gl.BLEND);
    for (let i = 0; i < visibleParts.length; i++) {
      drawPart(gl, engine, world, visibleParts[i], false, i + 1, transparentBg, pickPixel);
    }
    const px = new Uint8Array(4);
    gl.readPixels(pickPixel[0], pickPixel[1], 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
    const id = px[0] + (px[1] << 8) + (px[2] << 16);
    if (customFrame !== null) engine.frameIdx = prevFrame;
    if (id > 0 && id <= visibleParts.length) {
      const p = visibleParts[id - 1].part;
      return { name: p.name, bone: p.bone };
    }
    return null;
  }

  const vfxOpts = engine.vfxTransform
    ? {
        rootMat: composeRootMatrix(engine.vfxTransform),
        glowBoost: engine.vfxTransform.glowBoost ?? 1.0,
        opacityScale: engine.vfxTransform.opacityScale ?? 1.0,
      }
    : {};
  const opaque = visibleParts.filter((g) => g.part.material.opacity >= 0.995 && !isAdditiveMaterial(g.part.material));
  const trans = visibleParts.filter((g) => g.part.material.opacity < 0.995 && !isAdditiveMaterial(g.part.material));
  const additive = visibleParts.filter((g) => isAdditiveMaterial(g.part.material));

  // Pass 1: Inverted-hull ink outline for opaque outlined parts
  if (engine.showOutline) {
    gl.disable(gl.BLEND);
    for (const gp of opaque) {
      const isSel =
        !transparentBg &&
        ((engine.selectedPart && gp.part.name === engine.selectedPart) ||
          (engine.selectedBone && gp.part.bone === engine.selectedBone));
      if (gp.part.material.outline || isSel) {
        drawPart(gl, engine, world, gp, true, 0, transparentBg, null, vfxOpts);
      }
    }
  }

  // Pass 2: Opaque cel-shaded meshes
  gl.disable(gl.BLEND);
  for (const gp of opaque) {
    drawPart(gl, engine, world, gp, false, 0, transparentBg, null, vfxOpts);
  }

  // Pass 3a: Alpha-blended translucent parts
  if (trans.length) {
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.depthMask(false);
    for (const gp of trans) {
      drawPart(gl, engine, world, gp, false, 0, transparentBg, null, vfxOpts);
    }
    gl.depthMask(true);
    gl.disable(gl.BLEND);
  }

  // Pass 3b: Luminous Additive VFX Pass (SRC_ALPHA, ONE) matching game-client HDR VFX!
  if (additive.length) {
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE);
    gl.depthMask(false);
    for (const gp of additive) {
      drawPart(gl, engine, world, gp, false, 0, transparentBg, null, vfxOpts);
    }
    gl.depthMask(true);
    gl.disable(gl.BLEND);
  }

  // Pass 4: Interactive 3D XYZ Axis Drag Gizmo centered on selected part/bone
  if (!transparentBg && (engine.selectedPart || engine.selectedBone)) {
    drawGizmoOverlay(gl, engine, visibleParts, world, proj, view, baseExt);
  } else if (!transparentBg) {
    engine._gizmoScreen = null;
  }

  // Pass 4b: Workbench Animation Trail Arc & HitFrame 3D Reticle Overlay
  if (!transparentBg && !pickPixel && engine.animOverlay?.enabled) {
    drawAnimEventOverlay(gl, engine, proj, view);
  }

  // Pass 5: Kawase Bloom + Impact Flash + Chromatic Pulse composite to screen
  if (bloomActive) {
    engine.bloomPipeline.endAndComposite(w, h, {
      bloomIntensity: engine.bloomIntensity ?? 0.72,
      bloomThreshold: engine.bloomThreshold ?? 0.74,
      impactFlash: camFx.impactFlash || 0.0,
      chromatic: camFx.chromatic || 0.0,
    });
  }

  if (customFrame !== null) engine.frameIdx = prevFrame;
  return null;
}

export function exportEngineSpriteSheet(engine, renderFn, frameSize = 128, dirs = 8) {
  if (!engine.ir) return null;
  const dirYaws =
    dirs === 1
      ? [26]
      : dirs === 4
      ? [45, 135, -135, -45]
      : [0, 45, 90, 135, 180, -135, -90, -45];
  const clip = (engine.ir.animations || {})[engine.animName];
  const nFrames = clip ? clip.frames : 1;

  const oldW = engine.canvas.width;
  const oldH = engine.canvas.height;
  const oldOrtho = engine.orthoMode;
  engine.canvas.width = frameSize * 2;
  engine.canvas.height = frameSize * 2;
  engine.orthoMode = true;

  const outCanvas = document.createElement("canvas");
  outCanvas.width = frameSize * nFrames;
  outCanvas.height = frameSize * dirYaws.length;
  const ctx = outCanvas.getContext("2d");

  for (let r = 0; r < dirYaws.length; r++) {
    for (let c = 0; c < nFrames; c++) {
      renderFn({ transparentBg: true, hideGrid: true, customYaw: dirYaws[r], customFrame: c });
      ctx.drawImage(
        engine.canvas,
        0,
        0,
        engine.canvas.width,
        engine.canvas.height,
        c * frameSize,
        r * frameSize,
        frameSize,
        frameSize
      );
    }
  }
  engine.canvas.width = oldW;
  engine.canvas.height = oldH;
  engine.orthoMode = oldOrtho;
  return outCanvas.toDataURL("image/png");
}
