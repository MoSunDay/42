/**
 * WebGL2 GLSL 300 es shader sources and program compilation helpers
 * for XianForge Toon + Ink-Outline + Line/Gizmo rendering.
 */

export const TOON_VS = `#version 300 es
precision highp float;
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aNormal;
layout(location=2) in vec3 aColor;

uniform mat4 uProj;
uniform mat4 uView;
uniform mat4 uModel;
uniform float uOutlineExpand;

out vec3 vNormalView;
out vec3 vColor;

void main() {
  vec3 pos = aPos + aNormal * uOutlineExpand;
  vec4 worldPos = uModel * vec4(pos, 1.0);
  mat3 normalMat = transpose(inverse(mat3(uView * uModel)));
  vNormalView = normalize(normalMat * aNormal);
  vColor = aColor;
  gl_Position = uProj * uView * worldPos;
}`;

export const TOON_FS = `#version 300 es
precision highp float;
in vec3 vNormalView;
in vec3 vColor;

uniform float uMetallic;
uniform float uRoughness;
uniform float uEmissive;
uniform float uOpacity;
uniform int uUnlit;
uniform int uShaderType; // 0=cloth 1=skin 2=hair 3=metal 4=jade 5=unlit
uniform int uOutlinePass;
uniform vec3 uOutlineColor;
uniform int uPickMode;
uniform vec3 uPickColor;
uniform float uSelected;
uniform float uHitFlash;
uniform vec3 uHitFlashColor;
uniform float uGlowBoost;

out vec4 fragColor;

void main() {
  if (uPickMode == 1) {
    fragColor = vec4(uPickColor, 1.0);
    return;
  }
  if (uOutlinePass == 1) {
    if (uSelected > 0.5) {
      fragColor = vec4(1.0, 0.84, 0.32, 1.0);
      return;
    }
    // Hue-tinted dark ink outline matching Rust deferred renderer
    vec3 tinted = clamp(vColor * 0.24 + uOutlineColor * 0.62, 0.0, 1.0);
    fragColor = vec4(tinted, uOpacity);
    return;
  }
  if (uUnlit == 1 || uShaderType == 5) {
    float boost = max(0.35, uGlowBoost);
    vec3 uc = vColor * (1.0 + uEmissive * 0.55) * boost;
    if (uSelected > 0.5) uc = mix(uc, vec3(1.0, 0.88, 0.42), 0.28);
    fragColor = vec4(clamp(uc, 0.0, 2.2), uOpacity);
    return;
  }
  vec3 N = normalize(vNormalView);
  vec3 keyDir = normalize(vec3(-0.44, 0.70, 0.56));
  vec3 fillDir = normalize(vec3(0.62, 0.18, 0.40));
  vec3 viewDir = vec3(0.0, 0.0, 1.0);

  float ndotl = dot(N, keyDir);
  float ndotf = max(dot(N, fillDir), 0.0);
  float ndotv = max(N.z, 0.0);

  float b1 = smoothstep(-0.14, 0.08, ndotl);
  float b2 = smoothstep(0.44, 0.66, ndotl);
  vec3 shadowCol = vec3(0.56, 0.57, 0.70);
  vec3 midCol = vec3(0.94, 0.93, 0.93);
  vec3 litCol = vec3(1.07, 1.04, 0.98);

  vec3 light = mix(shadowCol, midCol, b1);
  light = mix(light, litCol, b2) + ndotf * vec3(0.07, 0.09, 0.14);
  vec3 col = vColor * light;

  if (uShaderType == 1) {
    // Skin warm peach subsurface wrap
    float sb1 = smoothstep(-0.24, 0.10, ndotl);
    float sb2 = smoothstep(0.48, 0.76, ndotl);
    vec3 sl = mix(vec3(0.80, 0.65, 0.64), vec3(0.99, 0.95, 0.93), sb1);
    sl = mix(sl, vec3(1.05, 1.02, 1.00), sb2);
    float sss = exp(-pow((ndotl + 0.06) / 0.22, 2.0)) * 0.09;
    col = vColor * sl + sss * vec3(0.95, 0.42, 0.36);
  } else if (uShaderType == 2) {
    // Hair anime angel-ring specular band
    float ring = exp(-pow((N.y - 0.36) / 0.13, 2.0)) * pow(max(N.z, 0.0), 1.2);
    float rm = clamp((ring - 0.32) / 0.24, 0.0, 1.0);
    vec3 hairHi = vColor * 0.55 + vec3(0.42, 0.44, 0.52);
    col = mix(col, hairHi, 0.45 * rm);
  } else if (uShaderType == 3 || uMetallic > 0.42) {
    // Metallic sky/horizon studio env reflection ramp
    vec3 R = 2.0 * N.z * N - viewDir;
    vec3 env = (R.y > 0.05)
      ? vec3(1.22, 1.18, 1.08) * (0.78 + 0.45 * clamp(R.y, 0.0, 1.0))
      : vec3(0.48, 0.44, 0.54) + 0.32 * clamp(1.0 + R.y, 0.0, 1.0);
    float hb = exp(-pow((R.y - 0.18) / 0.16, 2.0)) * 0.38;
    float mw = clamp(uMetallic, 0.45, 0.92);
    col = mix(col, vColor * (env + hb), 0.65 * mw);
  } else if (uShaderType == 4) {
    // Jade luminous wrap + wet Fresnel
    float fresnel = pow(1.0 - ndotv, 2.2) * 0.55;
    float innerGlow = pow(ndotv, 1.4) * 0.22;
    col = col * 0.86 + vColor * (0.28 + innerGlow) + fresnel * vec3(0.85, 0.98, 1.0);
  }

  float specPow = max(8.0, (1.0 - uRoughness) * 72.0);
  vec3 H = normalize(keyDir + viewDir);
  float spec = pow(max(dot(N, H), 0.0), specPow) * (0.12 + 0.85 * uMetallic) * (1.0 - 0.55 * uRoughness);
  vec3 specTint = mix(vec3(1.0, 0.98, 0.94), vColor, uMetallic);
  col += spec * specTint;

  float rimScale = (uShaderType == 1) ? 0.12 : (0.24 + 0.18 * uMetallic);
  float rim = pow(1.0 - ndotv, 2.6) * rimScale * clamp(ndotl + 0.55, 0.25, 1.0);
  col += rim * vec3(0.88, 0.94, 1.0);

  if (uEmissive > 0.01) {
    col = mix(col, vColor * 1.18, 0.52 * uEmissive);
  }
  if (uSelected > 0.5) {
    float selRim = pow(1.0 - ndotv, 1.6);
    col = mix(col, vec3(1.0, 0.86, 0.38), 0.18 + 0.42 * selRim);
  }
  if (uHitFlash > 0.01) {
    col = mix(col, uHitFlashColor, clamp(uHitFlash, 0.0, 0.92));
  }
  fragColor = vec4(clamp(col, 0.0, 1.8), uOpacity);
}`;

export const LINE_VS = `#version 300 es
precision highp float;
layout(location=0) in vec3 aPos;
uniform mat4 uProj;
uniform mat4 uView;
void main() { gl_Position = uProj * uView * vec4(aPos, 1.0); }`;

export const LINE_FS = `#version 300 es
precision highp float;
uniform vec4 uColor;
out vec4 fragColor;
void main() { fragColor = uColor; }`;

export function compileShader(gl, type, src) {
  const shader = gl.createShader(type);
  gl.shaderSource(shader, src);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    throw new Error(gl.getShaderInfoLog(shader));
  }
  return shader;
}

export function linkProgram(gl, vsSrc, fsSrc) {
  const prog = gl.createProgram();
  gl.attachShader(prog, compileShader(gl, gl.VERTEX_SHADER, vsSrc));
  gl.attachShader(prog, compileShader(gl, gl.FRAGMENT_SHADER, fsSrc));
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    throw new Error(gl.getProgramInfoLog(prog));
  }
  return prog;
}
