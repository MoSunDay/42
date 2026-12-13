/**
 * Pure-functional WebGL2 Dual-Pass Kawase Bloom + Impact Flash + Chromatic Pulse post-processor.
 * Zero JS `class` declarations; matches game-client HDR emissive punch inside XianForge Studio.
 */

import { linkProgram } from "./shaders.js";

const FULLSCREEN_VS = `#version 300 es
precision highp float;
const vec2 POS[3] = vec2[3](vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
out vec2 vUv;
void main() {
  vec2 p = POS[gl_VertexID];
  vUv = p * 0.5 + 0.5;
  gl_Position = vec4(p, 0.0, 1.0);
}`;

const BRIGHT_EXTRACT_FS = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uScene;
uniform float uThreshold;
out vec4 fragColor;
void main() {
  vec3 c = texture(uScene, vUv).rgb;
  float lum = dot(c, vec3(0.2126, 0.7152, 0.0722));
  float knee = 0.25;
  float soft = clamp((lum - uThreshold + knee) / (2.0 * knee), 0.0, 1.0);
  float w = max(lum - uThreshold, soft * soft * knee) / max(lum, 1e-4);
  fragColor = vec4(c * max(w, 0.0), 1.0);
}`;

const KAWASE_BLUR_FS = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uSrc;
uniform vec2 uTexel;
uniform float uOffset;
out vec4 fragColor;
void main() {
  vec2 o = uTexel * (uOffset + 0.5);
  vec3 sum = texture(uSrc, vUv + vec2(-o.x, -o.y)).rgb
           + texture(uSrc, vUv + vec2( o.x, -o.y)).rgb
           + texture(uSrc, vUv + vec2(-o.x,  o.y)).rgb
           + texture(uSrc, vUv + vec2( o.x,  o.y)).rgb;
  fragColor = vec4(sum * 0.25, 1.0);
}`;

const COMPOSITE_FS = `#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uScene;
uniform sampler2D uBloom;
uniform float uBloomIntensity;
uniform float uImpactFlash;
uniform float uChromatic;
out vec4 fragColor;
void main() {
  vec2 dir = (vUv - 0.5) * uChromatic * 0.018;
  vec3 base;
  if (uChromatic > 0.001) {
    base.r = texture(uScene, vUv + dir).r;
    base.g = texture(uScene, vUv).g;
    base.b = texture(uScene, vUv - dir).b;
  } else {
    base = texture(uScene, vUv).rgb;
  }
  vec3 bloom = texture(uBloom, vUv).rgb * uBloomIntensity;
  vec3 col = base + bloom;
  if (uImpactFlash > 0.001) {
    vec3 goldTint = vec3(1.0, 0.94, 0.78);
    col = mix(col, goldTint, clamp(uImpactFlash * 0.55, 0.0, 0.65));
  }
  // Gentle filmic shoulder to keep additive highlights luminous without harsh clip
  col = (col * (2.51 * col + 0.03)) / (col * (2.43 * col + 0.59) + 0.14);
  fragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}`;

const createColorTarget = (gl, w, h, withDepth) => {
  const fbo = gl.createFramebuffer();
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);

  gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);

  let depthRb = null;
  if (withDepth) {
    depthRb = gl.createRenderbuffer();
    gl.bindRenderbuffer(gl.RENDERBUFFER, depthRb);
    gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, w, h);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depthRb);
  }
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  return { fbo, tex, depthRb, w, h };
};

const disposeTarget = (gl, t) => {
  if (!t) return;
  if (t.depthRb) gl.deleteRenderbuffer(t.depthRb);
  if (t.tex) gl.deleteTexture(t.tex);
  if (t.fbo) gl.deleteFramebuffer(t.fbo);
};

export const createKawaseBloomPipeline = (gl) => {
  const progBright = linkProgram(gl, FULLSCREEN_VS, BRIGHT_EXTRACT_FS);
  const progBlur = linkProgram(gl, FULLSCREEN_VS, KAWASE_BLUR_FS);
  const progComp = linkProgram(gl, FULLSCREEN_VS, COMPOSITE_FS);
  const emptyVao = gl.createVertexArray();

  let sceneTarget = null;
  let bloomA = null;
  let bloomB = null;

  const ensureTargets = (w, h) => {
    const bw = Math.max(32, w >> 1);
    const bh = Math.max(32, h >> 1);
    if (sceneTarget && sceneTarget.w === w && sceneTarget.h === h) return true;
    disposeTarget(gl, sceneTarget);
    disposeTarget(gl, bloomA);
    disposeTarget(gl, bloomB);
    sceneTarget = createColorTarget(gl, w, h, true);
    bloomA = createColorTarget(gl, bw, bh, false);
    bloomB = createColorTarget(gl, bw, bh, false);
    return gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE;
  };

  const beginScene = (w, h) => {
    if (!ensureTargets(w, h)) return false;
    gl.bindFramebuffer(gl.FRAMEBUFFER, sceneTarget.fbo);
    gl.viewport(0, 0, w, h);
    return true;
  };

  const endAndComposite = (w, h, {
    bloomIntensity = 0.72,
    bloomThreshold = 0.74,
    impactFlash = 0.0,
    chromatic = 0.0,
  } = {}) => {
    if (!sceneTarget || !bloomA || !bloomB) return;
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.bindVertexArray(emptyVao);

    // 1. Bright extract -> bloomA (half-res)
    gl.bindFramebuffer(gl.FRAMEBUFFER, bloomA.fbo);
    gl.viewport(0, 0, bloomA.w, bloomA.h);
    gl.useProgram(progBright);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, sceneTarget.tex);
    gl.uniform1i(gl.getUniformLocation(progBright, "uScene"), 0);
    gl.uniform1f(gl.getUniformLocation(progBright, "uThreshold"), bloomThreshold);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    // 2. Dual Kawase blur ping-pong (offset 1.25 -> 2.50)
    gl.useProgram(progBlur);
    gl.uniform1i(gl.getUniformLocation(progBlur, "uSrc"), 0);
    gl.uniform2f(gl.getUniformLocation(progBlur, "uTexel"), 1 / bloomA.w, 1 / bloomA.h);

    gl.bindFramebuffer(gl.FRAMEBUFFER, bloomB.fbo);
    gl.bindTexture(gl.TEXTURE_2D, bloomA.tex);
    gl.uniform1f(gl.getUniformLocation(progBlur, "uOffset"), 1.25);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.bindFramebuffer(gl.FRAMEBUFFER, bloomA.fbo);
    gl.bindTexture(gl.TEXTURE_2D, bloomB.tex);
    gl.uniform1f(gl.getUniformLocation(progBlur, "uOffset"), 2.5);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    // 3. Final composite to default screen framebuffer
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, w, h);
    gl.useProgram(progComp);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, sceneTarget.tex);
    gl.uniform1i(gl.getUniformLocation(progComp, "uScene"), 0);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, bloomA.tex);
    gl.uniform1i(gl.getUniformLocation(progComp, "uBloom"), 1);
    gl.uniform1f(gl.getUniformLocation(progComp, "uBloomIntensity"), bloomIntensity);
    gl.uniform1f(gl.getUniformLocation(progComp, "uImpactFlash"), impactFlash);
    gl.uniform1f(gl.getUniformLocation(progComp, "uChromatic"), chromatic);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.bindVertexArray(null);
    gl.enable(gl.DEPTH_TEST);
  };

  const dispose = () => {
    disposeTarget(gl, sceneTarget);
    disposeTarget(gl, bloomA);
    disposeTarget(gl, bloomB);
    gl.deleteVertexArray(emptyVao);
    gl.deleteProgram(progBright);
    gl.deleteProgram(progBlur);
    gl.deleteProgram(progComp);
  };

  return Object.freeze({ beginScene, endAndComposite, dispose });
};
