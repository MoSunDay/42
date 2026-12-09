/**
 * Zero-dependency WebGL2 Toon + Ink-Outline 3D Renderer for XianForge IR models.
 * Supports 2.5D Orthographic Isometric Lock (经典 2.5D 斜 45° 等距视角), 3D Perspective Orbit,
 * Hierarchical FK Skeletal Animation, Emissive Glow, and Direct Transparent PNG/SpriteSheet Export.
 */

const Mat4 = {
  identity() {
    const m = new Float32Array(16);
    m[0] = m[5] = m[10] = m[15] = 1;
    return m;
  },
  multiply(a, b) {
    // Column-major 4x4 multiplication: out = a * b
    const out = new Float32Array(16);
    for (let c = 0; c < 4; c++) {
      for (let r = 0; r < 4; r++) {
        out[c * 4 + r] =
          a[0 * 4 + r] * b[c * 4 + 0] +
          a[1 * 4 + r] * b[c * 4 + 1] +
          a[2 * 4 + r] * b[c * 4 + 2] +
          a[3 * 4 + r] * b[c * 4 + 3];
      }
    }
    return out;
  },
  translate(tx, ty, tz) {
    const m = this.identity();
    m[12] = tx; m[13] = ty; m[14] = tz;
    return m;
  },
  scale(sx, sy, sz) {
    const m = this.identity();
    m[0] = sx; m[5] = sy; m[10] = sz;
    return m;
  },
  rotX(rad) {
    const c = Math.cos(rad), s = Math.sin(rad);
    const m = this.identity();
    m[5] = c; m[6] = s; m[9] = -s; m[10] = c;
    return m;
  },
  rotY(rad) {
    const c = Math.cos(rad), s = Math.sin(rad);
    const m = this.identity();
    m[0] = c; m[2] = -s; m[8] = s; m[10] = c;
    return m;
  },
  rotZ(rad) {
    const c = Math.cos(rad), s = Math.sin(rad);
    const m = this.identity();
    m[0] = c; m[1] = s; m[4] = -s; m[5] = c;
    return m;
  },
  trs(pos, rotDeg, scl) {
    let m = this.translate(pos[0], pos[1], pos[2]);
    if (rotDeg[2]) m = this.multiply(m, this.rotZ(rotDeg[2] * Math.PI / 180));
    if (rotDeg[1]) m = this.multiply(m, this.rotY(rotDeg[1] * Math.PI / 180));
    if (rotDeg[0]) m = this.multiply(m, this.rotX(rotDeg[0] * Math.PI / 180));
    if (scl[0] !== 1 || scl[1] !== 1 || scl[2] !== 1) {
      m = this.multiply(m, this.scale(scl[0], scl[1], scl[2]));
    }
    return m;
  },
  lookAt(eye, target, up) {
    let fx = target[0] - eye[0], fy = target[1] - eye[1], fz = target[2] - eye[2];
    let fl = Math.hypot(fx, fy, fz) || 1;
    fx /= fl; fy /= fl; fz /= fl;
    // r = normalize(cross(f, up))
    let rx = fy * up[2] - fz * up[1];
    let ry = fz * up[0] - fx * up[2];
    let rz = fx * up[1] - fy * up[0];
    let rl = Math.hypot(rx, ry, rz) || 1;
    rx /= rl; ry /= rl; rz /= rl;
    // u = cross(r, f)
    const ux = ry * fz - rz * fy;
    const uy = rz * fx - rx * fz;
    const uz = rx * fy - ry * fx;
    const m = new Float32Array(16);
    m[0] = rx;  m[4] = ry;  m[8]  = rz;  m[12] = -(rx * eye[0] + ry * eye[1] + rz * eye[2]);
    m[1] = ux;  m[5] = uy;  m[9]  = uz;  m[13] = -(ux * eye[0] + uy * eye[1] + uz * eye[2]);
    m[2] = -fx; m[6] = -fy; m[10] = -fz; m[14] = (fx * eye[0] + fy * eye[1] + fz * eye[2]);
    m[3] = 0;   m[7] = 0;   m[11] = 0;   m[15] = 1;
    return m;
  },
  ortho(left, right, bottom, top, near, far) {
    const m = new Float32Array(16);
    m[0] = 2 / (right - left);
    m[5] = 2 / (top - bottom);
    m[10] = -2 / (far - near);
    m[12] = -(right + left) / (right - left);
    m[13] = -(top + bottom) / (top - bottom);
    m[14] = -(far + near) / (far - near);
    m[15] = 1;
    return m;
  },
  perspective(fovDeg, aspect, near, far) {
    const f = 1 / Math.tan((fovDeg * Math.PI) / 360);
    const m = new Float32Array(16);
    m[0] = f / aspect;
    m[5] = f;
    m[10] = (far + near) / (near - far);
    m[11] = -1;
    m[14] = (2 * far * near) / (near - far);
    return m;
  },
};

const TOON_VS = `#version 300 es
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

const TOON_FS = `#version 300 es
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
    vec3 uc = clamp(vColor * (1.0 + uEmissive * 0.35), 0.0, 1.0);
    if (uSelected > 0.5) uc = mix(uc, vec3(1.0, 0.88, 0.42), 0.28);
    fragColor = vec4(uc, uOpacity);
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
  fragColor = vec4(clamp(col, 0.0, 1.0), uOpacity);
}`;

const LINE_VS = `#version 300 es
precision highp float;
layout(location=0) in vec3 aPos;
uniform mat4 uProj;
uniform mat4 uView;
void main() { gl_Position = uProj * uView * vec4(aPos, 1.0); }`;

const LINE_FS = `#version 300 es
precision highp float;
uniform vec4 uColor;
out vec4 fragColor;
void main() { fragColor = uColor; }`;

export class XianWebGLEngine {
  constructor(canvas) {
    this.canvas = canvas;
    this.gl = canvas.getContext("webgl2", { antialias: true, alpha: true, preserveDrawingBuffer: true });
    if (!this.gl) throw new Error("WebGL2 is not supported in this browser");

    this.program = this._linkProgram(TOON_VS, TOON_FS);
    this.lineProgram = this._linkProgram(LINE_VS, LINE_FS);
    this.gridVao = this._buildGrid();

    this.ir = null;
    this.gpuParts = [];
    this.yawDeg = 35;
    this.pitchDeg = 28;
    this.zoom = 1.0;
    this.orthoMode = true;
    this.showGrid = true;
    this.showOutline = true;
    this.selectedPart = null;
    this.selectedBone = null;
    this.gizmoMode = "move"; // "move" | "scale"
    this.onPickPart = null;
    this.onGizmoDrag = null;
    this._gizmoOrigin = null;
    this._gizmoScreen = null;
    this._activeAxis = null;
    this._lastProj = null;
    this._lastView = null;
    this.gizmoVao = this._buildGizmoBuf();
    this.animName = "idle";
    this.frameIdx = 0;
    this.playing = true;
    this._lastTime = 0;
    this._animAccum = 0;
    this._setupControls();
    this._loop(0);
  }

  _compileShader(type, src) {
    const gl = this.gl;
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      throw new Error(gl.getShaderInfoLog(s));
    }
    return s;
  }

  _linkProgram(vsSrc, fsSrc) {
    const gl = this.gl;
    const p = gl.createProgram();
    gl.attachShader(p, this._compileShader(gl.VERTEX_SHADER, vsSrc));
    gl.attachShader(p, this._compileShader(gl.FRAGMENT_SHADER, fsSrc));
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(p));
    }
    return p;
  }

  _buildGrid() {
    const gl = this.gl;
    const pts = [];
    const n = 6, step = 0.25;
    const ext = n * step;
    for (let i = -n; i <= n; i++) {
      const p = i * step;
      pts.push(-ext, 0, p, ext, 0, p);
      pts.push(p, 0, -ext, p, 0, ext);
    }
    const vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(pts), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    return { vao, count: pts.length / 3 };
  }

  _buildGizmoBuf() {
    const gl = this.gl;
    const vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    const vbo = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(18), gl.DYNAMIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    return { vao, vbo };
  }

  _projectToCss(pt) {
    if (!this._lastProj || !this._lastView) return null;
    const vp = Mat4.multiply(this._lastProj, this._lastView);
    const x = pt[0], y = pt[1], z = pt[2];
    const cx = vp[0] * x + vp[4] * y + vp[8] * z + vp[12];
    const cy = vp[1] * x + vp[5] * y + vp[9] * z + vp[13];
    const cw = vp[3] * x + vp[7] * y + vp[11] * z + vp[15];
    if (Math.abs(cw) < 1e-5) return null;
    const rect = this.canvas.getBoundingClientRect();
    return [
      ((cx / cw) * 0.5 + 0.5) * rect.width,
      (1 - ((cy / cw) * 0.5 + 0.5)) * rect.height,
    ];
  }

  _hitTestGizmo(clientX, clientY) {
    if (!this._gizmoScreen) return null;
    const rect = this.canvas.getBoundingClientRect();
    const mx = clientX - rect.left;
    const my = clientY - rect.top;
    const o = this._gizmoScreen.origin;
    let bestAxis = null;
    let bestDist = 18;
    for (const axis of ["x", "y", "z"]) {
      const tip = this._gizmoScreen[axis];
      if (!tip) continue;
      // Distance from point (mx, my) to segment o -> tip
      const vx = tip[0] - o[0], vy = tip[1] - o[1];
      const len2 = vx * vx + vy * vy;
      if (len2 < 9) continue;
      const t = Math.max(0.15, Math.min(1.15, ((mx - o[0]) * vx + (my - o[1]) * vy) / len2));
      const px = o[0] + t * vx, py = o[1] + t * vy;
      const d = Math.hypot(mx - px, my - py);
      if (d < bestDist) {
        bestDist = d;
        bestAxis = axis;
      }
    }
    return bestAxis;
  }

  _setupControls() {
    let dragging = false, downX = 0, downY = 0, lastX = 0, lastY = 0, moved = 0;
    let gizmoStartX = 0, gizmoStartY = 0, gizmoLastDelta = 0;
    this.canvas.addEventListener("pointerdown", (e) => {
      const hitAxis = this._hitTestGizmo(e.clientX, e.clientY);
      if (hitAxis) {
        this._activeAxis = hitAxis;
        gizmoStartX = e.clientX;
        gizmoStartY = e.clientY;
        gizmoLastDelta = 0;
        this.canvas.setPointerCapture(e.pointerId);
        return;
      }
      dragging = true;
      downX = lastX = e.clientX;
      downY = lastY = e.clientY;
      moved = 0;
      this.canvas.setPointerCapture(e.pointerId);
    });
    this.canvas.addEventListener("pointermove", (e) => {
      if (this._activeAxis && this._gizmoScreen) {
        const o = this._gizmoScreen.origin;
        const tip = this._gizmoScreen[this._activeAxis];
        const ax = tip[0] - o[0], ay = tip[1] - o[1];
        const alen = Math.hypot(ax, ay) || 1;
        const projPx = ((e.clientX - gizmoStartX) * ax + (e.clientY - gizmoStartY) * ay) / alen;
        const worldLen = this._gizmoScreen.worldLen || 0.28;
        const totalDelta = (projPx / alen) * worldLen;
        const step = totalDelta - gizmoLastDelta;
        gizmoLastDelta = totalDelta;
        if (Math.abs(step) > 0.001 && this.onGizmoDrag) {
          this.onGizmoDrag(this._activeAxis, step, false);
        }
        return;
      }
      if (!dragging) return;
      const dx = e.clientX - lastX, dy = e.clientY - lastY;
      lastX = e.clientX; lastY = e.clientY;
      moved += Math.hypot(dx, dy);
      this.yawDeg -= dx * 0.65;
      this.pitchDeg = Math.max(-20, Math.min(75, this.pitchDeg + dy * 0.5));
    });
    this.canvas.addEventListener("pointerup", (e) => {
      if (this._activeAxis) {
        const ax = this._activeAxis;
        this._activeAxis = null;
        if (this.onGizmoDrag) this.onGizmoDrag(ax, 0, true);
        return;
      }
      if (dragging && moved < 5 && this.ir) {
        const hit = this.pickPartAt(e.clientX, e.clientY);
        if (this.onPickPart) this.onPickPart(hit);
      }
      dragging = false;
    });
    this.canvas.addEventListener("wheel", (e) => {
      e.preventDefault();
      this.zoom = Math.max(0.45, Math.min(2.6, this.zoom * (e.deltaY > 0 ? 1.08 : 0.92)));
    }, { passive: false });
  }

  pickPartAt(clientX, clientY) {
    if (!this.ir || !this.gpuParts.length) return null;
    const rect = this.canvas.getBoundingClientRect();
    const dpr = this.canvas.width / Math.max(1, rect.width);
    const px = Math.floor((clientX - rect.left) * dpr);
    const py = Math.floor(this.canvas.height - 1 - (clientY - rect.top) * dpr);
    if (px < 0 || py < 0 || px >= this.canvas.width || py >= this.canvas.height) return null;

    const picked = this.renderScene({ pickPixel: [px, py] });
    // Immediately repaint normal view so user never sees the color-ID pass
    this.renderScene();
    return picked;
  }

  loadIR(ir) {
    const gl = this.gl;
    for (const gp of this.gpuParts) {
      gl.deleteVertexArray(gp.vao);
      gl.deleteBuffer(gp.vboPos);
      gl.deleteBuffer(gp.vboNrm);
      gl.deleteBuffer(gp.vboCol);
      gl.deleteBuffer(gp.ebo);
    }
    this.gpuParts = [];
    this.ir = ir;

    for (const part of ir.parts || []) {
      if (!part.vertices.length || !part.faces.length) continue;
      const vao = gl.createVertexArray();
      gl.bindVertexArray(vao);

      const vboPos = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, vboPos);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(part.vertices), gl.STATIC_DRAW);
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);

      const vboNrm = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, vboNrm);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(part.normals), gl.STATIC_DRAW);
      gl.enableVertexAttribArray(1);
      gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 0, 0);

      const vboCol = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, vboCol);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(part.colors), gl.STATIC_DRAW);
      gl.enableVertexAttribArray(2);
      gl.vertexAttribPointer(2, 3, gl.FLOAT, false, 0, 0);

      const ebo = gl.createBuffer();
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ebo);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint32Array(part.faces), gl.STATIC_DRAW);

      gl.bindVertexArray(null);
      this.gpuParts.push({
        part, vao, vboPos, vboNrm, vboCol, ebo, count: part.faces.length,
      });
    }

    const animKeys = Object.keys(ir.animations || {});
    if (!animKeys.includes(this.animName)) {
      this.animName = animKeys[0] || "idle";
      this.frameIdx = 0;
    }
  }

  _evalBones() {
    const ir = this.ir;
    const clip = (ir.animations || {})[this.animName];
    let pose = {};
    let phase = 0;
    if (clip && clip.frame_poses && clip.frame_poses.length) {
      const idx = this.frameIdx % clip.frame_poses.length;
      pose = clip.frame_poses[idx] || {};
      phase = idx / Math.max(1, clip.frame_poses.length);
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
    for (const bn of ir.bone_order || []) resolve(bn);
    return { world, phase };
  }

  resizeToDisplaySize() {
    const rect = this.canvas.getBoundingClientRect();
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const tw = Math.max(100, Math.round(rect.width * dpr));
    const th = Math.max(100, Math.round(rect.height * dpr));
    if (this.canvas.width !== tw || this.canvas.height !== th) {
      this.canvas.width = tw;
      this.canvas.height = th;
    }
  }

  renderScene({ transparentBg = false, hideGrid = false, customYaw = null, customFrame = null, pickPixel = null } = {}) {
    if (!transparentBg && !pickPixel) this.resizeToDisplaySize();
    const gl = this.gl;
    const w = this.canvas.width, h = this.canvas.height;
    gl.viewport(0, 0, w, h);
    if (pickPixel || transparentBg) {
      gl.clearColor(0, 0, 0, 0);
    } else {
      gl.clearColor(0.11, 0.13, 0.18, 1.0);
    }
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    if (!this.ir) return null;

    const prevFrame = this.frameIdx;
    if (customFrame !== null) this.frameIdx = customFrame;
    const yaw = (customYaw !== null ? customYaw : this.yawDeg) * Math.PI / 180;
    const pitch = this.pitchDeg * Math.PI / 180;

    const st = this.ir.stats || {};
    const bmin = st.bounds_min || [-0.5, 0, -0.5];
    const bmax = st.bounds_max || [0.5, 1.3, 0.5];
    const hSpan = Math.max(0.6, bmax[1] - bmin[1]);
    const xSpan = Math.max(0.6, bmax[0] - bmin[0]);
    const zSpan = Math.max(0.6, bmax[2] - bmin[2]);
    const ty = (this.ir.category === "item" || this.ir.category === "vfx") ? (bmin[1] + bmax[1]) * 0.5 : Math.max(0.45, bmax[1] * 0.50);
    const dist = 5.5;
    const cp = Math.cos(pitch);
    const eye = [dist * Math.sin(yaw) * cp, ty + dist * Math.sin(pitch), dist * Math.cos(yaw) * cp];
    const view = Mat4.lookAt(eye, [0, ty, 0], [0, 1, 0]);
    const aspect = w / Math.max(1, h);
    const baseExt = this.ir.category === "item"
      ? 0.72
      : Math.max(1.02, hSpan * 0.68, Math.max(xSpan, zSpan) * 0.65);
    const halfExt = baseExt * this.zoom;
    const proj = this.orthoMode
      ? Mat4.ortho(-halfExt * aspect, halfExt * aspect, -halfExt, halfExt, 0.1, 20.0)
      : Mat4.perspective(30 * this.zoom, aspect, 0.1, 30.0);
    if (!transparentBg && !pickPixel) {
      this._lastProj = proj;
      this._lastView = view;
    }

    gl.enable(gl.DEPTH_TEST);

    // Optional ground reference grid
    if (this.showGrid && !hideGrid && !pickPixel && this.ir.category !== "item") {
      gl.useProgram(this.lineProgram);
      gl.uniformMatrix4fv(gl.getUniformLocation(this.lineProgram, "uProj"), false, proj);
      gl.uniformMatrix4fv(gl.getUniformLocation(this.lineProgram, "uView"), false, view);
      gl.uniform4f(gl.getUniformLocation(this.lineProgram, "uColor"), 0.32, 0.38, 0.52, 0.45);
      gl.bindVertexArray(this.gridVao.vao);
      gl.drawArrays(gl.LINES, 0, this.gridVao.count);
    }

    const { world, phase } = this._evalBones();
    gl.useProgram(this.program);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.program, "uProj"), false, proj);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.program, "uView"), false, view);
    gl.uniform3f(gl.getUniformLocation(this.program, "uOutlineColor"), 0.118, 0.094, 0.149);

    const visibleParts = this.gpuParts.filter(({ part }) => {
      if (part.visible_anims && !part.visible_anims.includes(this.animName)) return false;
      if (part.visible_phase && (phase < part.visible_phase[0] || phase > part.visible_phase[1])) return false;
      return true;
    });

    const opaque = visibleParts.filter((g) => g.part.material.opacity >= 0.995);
    const trans = visibleParts.filter((g) => g.part.material.opacity < 0.995);

    const drawPart = (gp, outlinePass, pickId = 0) => {
      const m = gp.part.material;
      const modelMat = world[gp.part.bone] || Mat4.identity();
      gl.uniformMatrix4fv(gl.getUniformLocation(this.program, "uModel"), false, modelMat);
      gl.uniform1f(gl.getUniformLocation(this.program, "uMetallic"), m.metallic);
      gl.uniform1f(gl.getUniformLocation(this.program, "uRoughness"), m.roughness);
      gl.uniform1f(gl.getUniformLocation(this.program, "uEmissive"), m.emissive);
      gl.uniform1f(gl.getUniformLocation(this.program, "uOpacity"), m.opacity);
      const SHADER_MAP = { cloth: 0, skin: 1, hair: 2, metal: 3, jade: 4, vfx: 5 };
      const shType = m.unlit ? 5 : (SHADER_MAP[m.shader] ?? (m.metallic > 0.42 ? 3 : 0));
      gl.uniform1i(gl.getUniformLocation(this.program, "uUnlit"), m.unlit ? 1 : 0);
      gl.uniform1i(gl.getUniformLocation(this.program, "uShaderType"), shType);
      gl.uniform1i(gl.getUniformLocation(this.program, "uOutlinePass"), outlinePass ? 1 : 0);
      const isSel = !transparentBg && !pickPixel && (
        (this.selectedPart && gp.part.name === this.selectedPart) ||
        (this.selectedBone && gp.part.bone === this.selectedBone)
      );
      gl.uniform1f(gl.getUniformLocation(this.program, "uSelected"), isSel ? 1.0 : 0.0);
      gl.uniform1f(gl.getUniformLocation(this.program, "uOutlineExpand"), outlinePass ? (isSel ? 0.015 : 0.0095) : 0.0);
      gl.uniform1i(gl.getUniformLocation(this.program, "uPickMode"), pickId > 0 ? 1 : 0);
      if (pickId > 0) {
        const r = (pickId & 255) / 255;
        const g = ((pickId >> 8) & 255) / 255;
        const b = ((pickId >> 16) & 255) / 255;
        gl.uniform3f(gl.getUniformLocation(this.program, "uPickColor"), r, g, b);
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
    };

    if (pickPixel) {
      gl.disable(gl.BLEND);
      for (let i = 0; i < visibleParts.length; i++) {
        drawPart(visibleParts[i], false, i + 1);
      }
      const px = new Uint8Array(4);
      gl.readPixels(pickPixel[0], pickPixel[1], 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
      const id = px[0] + (px[1] << 8) + (px[2] << 16);
      // Pass 4: Interactive 3D XYZ Axis Drag Gizmo centered on selected part/bone!
    if (!transparentBg && !pickPixel && (this.selectedPart || this.selectedBone)) {
      let origin = null;
      if (this.selectedPart) {
        const gp = visibleParts.find((g) => g.part.name === this.selectedPart);
        if (gp && gp.part.vertices.length >= 3) {
          const v = gp.part.vertices;
          let mnx = Infinity, mny = Infinity, mnz = Infinity, mxx = -Infinity, mxy = -Infinity, mxz = -Infinity;
          for (let i = 0; i < v.length; i += 3) {
            if (v[i] < mnx) mnx = v[i]; if (v[i] > mxx) mxx = v[i];
            if (v[i + 1] < mny) mny = v[i + 1]; if (v[i + 1] > mxy) mxy = v[i + 1];
            if (v[i + 2] < mnz) mnz = v[i + 2]; if (v[i + 2] > mxz) mxz = v[i + 2];
          }
          const lx = (mnx + mxx) * 0.5, ly = (mny + mxy) * 0.5, lz = (mnz + mxz) * 0.5;
          const wm = world[gp.part.bone] || Mat4.identity();
          origin = [
            wm[0] * lx + wm[4] * ly + wm[8] * lz + wm[12],
            wm[1] * lx + wm[5] * ly + wm[9] * lz + wm[13],
            wm[2] * lx + wm[6] * ly + wm[10] * lz + wm[14],
          ];
        }
      } else if (this.selectedBone && world[this.selectedBone]) {
        const wm = world[this.selectedBone];
        origin = [wm[12], wm[13], wm[14]];
      }
      if (origin) {
        const glen = Math.max(0.22, baseExt * 0.28);
        const axes = [
          { key: "x", dir: [glen, 0, 0], col: this._activeAxis === "x" ? [1, 0.9, 0.3, 1] : [0.98, 0.32, 0.32, 1] },
          { key: "y", dir: [0, glen, 0], col: this._activeAxis === "y" ? [1, 0.9, 0.3, 1] : [0.24, 0.92, 0.45, 1] },
          { key: "z", dir: [0, 0, glen], col: this._activeAxis === "z" ? [1, 0.9, 0.3, 1] : [0.30, 0.68, 1.0, 1] },
        ];
        this._gizmoOrigin = origin;
        this._gizmoScreen = {
          origin: this._projectToCss(origin),
          worldLen: glen,
        };
        gl.disable(gl.DEPTH_TEST);
        gl.useProgram(this.lineProgram);
        gl.uniformMatrix4fv(gl.getUniformLocation(this.lineProgram, "uProj"), false, proj);
        gl.uniformMatrix4fv(gl.getUniformLocation(this.lineProgram, "uView"), false, view);
        gl.bindVertexArray(this.gizmoVao.vao);
        gl.bindBuffer(gl.ARRAY_BUFFER, this.gizmoVao.vbo);
        for (const ax of axes) {
          const tip = [origin[0] + ax.dir[0], origin[1] + ax.dir[1], origin[2] + ax.dir[2]];
          this._gizmoScreen[ax.key] = this._projectToCss(tip);
          // Main axis shaft + subtle V-arrowhead (3 line segments = 6 vertices)
          const h1 = ax.key === "y" ? [tip[0] - glen * 0.14, tip[1] - glen * 0.18, tip[2]] : [tip[0] - ax.dir[0] * 0.22, tip[1] + glen * 0.12, tip[2] - ax.dir[2] * 0.22];
          const h2 = ax.key === "y" ? [tip[0] + glen * 0.14, tip[1] - glen * 0.18, tip[2]] : [tip[0] - ax.dir[0] * 0.22, tip[1] - glen * 0.12, tip[2] - ax.dir[2] * 0.22];
          const pts = new Float32Array([
            origin[0], origin[1], origin[2], tip[0], tip[1], tip[2],
            tip[0], tip[1], tip[2], h1[0], h1[1], h1[2],
            tip[0], tip[1], tip[2], h2[0], h2[1], h2[2],
          ]);
          gl.bufferSubData(gl.ARRAY_BUFFER, 0, pts);
          gl.uniform4f(gl.getUniformLocation(this.lineProgram, "uColor"), ax.col[0], ax.col[1], ax.col[2], ax.col[3]);
          gl.drawArrays(gl.LINES, 0, 6);
        }
        gl.bindVertexArray(null);
        gl.enable(gl.DEPTH_TEST);
      } else {
        this._gizmoScreen = null;
      }
    } else if (!transparentBg && !pickPixel) {
      this._gizmoScreen = null;
    }

    if (customFrame !== null) this.frameIdx = prevFrame;
      if (id > 0 && id <= visibleParts.length) {
        const p = visibleParts[id - 1].part;
        return { name: p.name, bone: p.bone };
      }
      return null;
    }

    // Pass 1: Inverted-hull ink outline for opaque outlined parts
    if (this.showOutline) {
      gl.disable(gl.BLEND);
      for (const gp of opaque) {
        const isSel = !transparentBg && ((this.selectedPart && gp.part.name === this.selectedPart) || (this.selectedBone && gp.part.bone === this.selectedBone));
        if (gp.part.material.outline || isSel) drawPart(gp, true);
      }
    }

    // Pass 2: Opaque cel-shaded meshes
    gl.disable(gl.BLEND);
    for (const gp of opaque) drawPart(gp, false);

    // Pass 3: Translucent VFX (slash arc / magic ring)
    if (trans.length) {
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      for (const gp of trans) drawPart(gp, false);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
    }

    // Pass 4: Interactive 3D XYZ Axis Drag Gizmo centered on selected part/bone!
    if (!transparentBg && !pickPixel && (this.selectedPart || this.selectedBone)) {
      let origin = null;
      if (this.selectedPart) {
        const gp = visibleParts.find((g) => g.part.name === this.selectedPart);
        if (gp && gp.part.vertices.length >= 3) {
          const v = gp.part.vertices;
          let mnx = Infinity, mny = Infinity, mnz = Infinity, mxx = -Infinity, mxy = -Infinity, mxz = -Infinity;
          for (let i = 0; i < v.length; i += 3) {
            if (v[i] < mnx) mnx = v[i]; if (v[i] > mxx) mxx = v[i];
            if (v[i + 1] < mny) mny = v[i + 1]; if (v[i + 1] > mxy) mxy = v[i + 1];
            if (v[i + 2] < mnz) mnz = v[i + 2]; if (v[i + 2] > mxz) mxz = v[i + 2];
          }
          const lx = (mnx + mxx) * 0.5, ly = (mny + mxy) * 0.5, lz = (mnz + mxz) * 0.5;
          const wm = world[gp.part.bone] || Mat4.identity();
          origin = [
            wm[0] * lx + wm[4] * ly + wm[8] * lz + wm[12],
            wm[1] * lx + wm[5] * ly + wm[9] * lz + wm[13],
            wm[2] * lx + wm[6] * ly + wm[10] * lz + wm[14],
          ];
        }
      } else if (this.selectedBone && world[this.selectedBone]) {
        const wm = world[this.selectedBone];
        origin = [wm[12], wm[13], wm[14]];
      }
      if (origin) {
        const glen = Math.max(0.22, baseExt * 0.28);
        const axes = [
          { key: "x", dir: [glen, 0, 0], col: this._activeAxis === "x" ? [1, 0.9, 0.3, 1] : [0.98, 0.32, 0.32, 1] },
          { key: "y", dir: [0, glen, 0], col: this._activeAxis === "y" ? [1, 0.9, 0.3, 1] : [0.24, 0.92, 0.45, 1] },
          { key: "z", dir: [0, 0, glen], col: this._activeAxis === "z" ? [1, 0.9, 0.3, 1] : [0.30, 0.68, 1.0, 1] },
        ];
        this._gizmoOrigin = origin;
        this._gizmoScreen = {
          origin: this._projectToCss(origin),
          worldLen: glen,
        };
        gl.disable(gl.DEPTH_TEST);
        gl.useProgram(this.lineProgram);
        gl.uniformMatrix4fv(gl.getUniformLocation(this.lineProgram, "uProj"), false, proj);
        gl.uniformMatrix4fv(gl.getUniformLocation(this.lineProgram, "uView"), false, view);
        gl.bindVertexArray(this.gizmoVao.vao);
        gl.bindBuffer(gl.ARRAY_BUFFER, this.gizmoVao.vbo);
        for (const ax of axes) {
          const tip = [origin[0] + ax.dir[0], origin[1] + ax.dir[1], origin[2] + ax.dir[2]];
          this._gizmoScreen[ax.key] = this._projectToCss(tip);
          // Main axis shaft + subtle V-arrowhead (3 line segments = 6 vertices)
          const h1 = ax.key === "y" ? [tip[0] - glen * 0.14, tip[1] - glen * 0.18, tip[2]] : [tip[0] - ax.dir[0] * 0.22, tip[1] + glen * 0.12, tip[2] - ax.dir[2] * 0.22];
          const h2 = ax.key === "y" ? [tip[0] + glen * 0.14, tip[1] - glen * 0.18, tip[2]] : [tip[0] - ax.dir[0] * 0.22, tip[1] - glen * 0.12, tip[2] - ax.dir[2] * 0.22];
          const pts = new Float32Array([
            origin[0], origin[1], origin[2], tip[0], tip[1], tip[2],
            tip[0], tip[1], tip[2], h1[0], h1[1], h1[2],
            tip[0], tip[1], tip[2], h2[0], h2[1], h2[2],
          ]);
          gl.bufferSubData(gl.ARRAY_BUFFER, 0, pts);
          gl.uniform4f(gl.getUniformLocation(this.lineProgram, "uColor"), ax.col[0], ax.col[1], ax.col[2], ax.col[3]);
          gl.drawArrays(gl.LINES, 0, 6);
        }
        gl.bindVertexArray(null);
        gl.enable(gl.DEPTH_TEST);
      } else {
        this._gizmoScreen = null;
      }
    } else if (!transparentBg && !pickPixel) {
      this._gizmoScreen = null;
    }

    if (customFrame !== null) this.frameIdx = prevFrame;
  }

  exportWebGLSpriteSheet(frameSize = 128, dirs = 8) {
    if (!this.ir) return null;
    const dirYaws = dirs === 1 ? [26] : (dirs === 4 ? [45, 135, -135, -45] : [0, 45, 90, 135, 180, -135, -90, -45]);
    const clip = (this.ir.animations || {})[this.animName];
    const nFrames = clip ? clip.frames : 1;

    const oldW = this.canvas.width, oldH = this.canvas.height, oldOrtho = this.orthoMode;
    this.canvas.width = frameSize * 2;
    this.canvas.height = frameSize * 2;
    this.orthoMode = true;

    const outCanvas = document.createElement("canvas");
    outCanvas.width = frameSize * nFrames;
    outCanvas.height = frameSize * dirYaws.length;
    const ctx = outCanvas.getContext("2d");

    for (let r = 0; r < dirYaws.length; r++) {
      for (let c = 0; c < nFrames; c++) {
        this.renderScene({ transparentBg: true, hideGrid: true, customYaw: dirYaws[r], customFrame: c });
        ctx.drawImage(this.canvas, 0, 0, this.canvas.width, this.canvas.height, c * frameSize, r * frameSize, frameSize, frameSize);
      }
    }
    this.canvas.width = oldW;
    this.canvas.height = oldH;
    this.orthoMode = oldOrtho;
    return outCanvas.toDataURL("image/png");
  }

  _loop(ts) {
    const dt = (ts - this._lastTime) / 1000;
    this._lastTime = ts;
    if (this.ir && this.playing) {
      const clip = (this.ir.animations || {})[this.animName];
      if (clip && clip.frames > 1) {
        this._animAccum += dt;
        const step = 1 / Math.max(1, clip.fps || 8);
        if (this._animAccum >= step) {
          this._animAccum %= step;
          this.frameIdx = (this.frameIdx + 1) % clip.frames;
          if (this.onFrameChange) this.onFrameChange(this.frameIdx, clip.frames);
        }
      }
    }
    // Match canvas backing size to CSS box
    const rect = this.canvas.getBoundingClientRect();
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const tw = Math.max(100, Math.round(rect.width * dpr));
    const th = Math.max(100, Math.round(rect.height * dpr));
    if (this.canvas.width !== tw || this.canvas.height !== th) {
      this.canvas.width = tw;
      this.canvas.height = th;
    }
    this.renderScene();
    requestAnimationFrame((t) => this._loop(t));
  }
}
