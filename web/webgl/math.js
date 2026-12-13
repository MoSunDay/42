/**
 * Pure column-major 4x4 matrix math and 3D-to-CSS projection helpers
 * for the XianForge WebGL2 Toon renderer.
 */

export const Mat4 = {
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
    const m = Mat4.identity();
    m[12] = tx;
    m[13] = ty;
    m[14] = tz;
    return m;
  },

  scale(sx, sy, sz) {
    const m = Mat4.identity();
    m[0] = sx;
    m[5] = sy;
    m[10] = sz;
    return m;
  },

  rotX(rad) {
    const c = Math.cos(rad);
    const s = Math.sin(rad);
    const m = Mat4.identity();
    m[5] = c;
    m[6] = s;
    m[9] = -s;
    m[10] = c;
    return m;
  },

  rotY(rad) {
    const c = Math.cos(rad);
    const s = Math.sin(rad);
    const m = Mat4.identity();
    m[0] = c;
    m[2] = -s;
    m[8] = s;
    m[10] = c;
    return m;
  },

  rotZ(rad) {
    const c = Math.cos(rad);
    const s = Math.sin(rad);
    const m = Mat4.identity();
    m[0] = c;
    m[1] = s;
    m[4] = -s;
    m[5] = c;
    return m;
  },

  trs(pos, rotDeg, scl) {
    let m = Mat4.translate(pos[0], pos[1], pos[2]);
    if (rotDeg[2]) m = Mat4.multiply(m, Mat4.rotZ((rotDeg[2] * Math.PI) / 180));
    if (rotDeg[1]) m = Mat4.multiply(m, Mat4.rotY((rotDeg[1] * Math.PI) / 180));
    if (rotDeg[0]) m = Mat4.multiply(m, Mat4.rotX((rotDeg[0] * Math.PI) / 180));
    if (scl[0] !== 1 || scl[1] !== 1 || scl[2] !== 1) {
      m = Mat4.multiply(m, Mat4.scale(scl[0], scl[1], scl[2]));
    }
    return m;
  },

  lookAt(eye, target, up) {
    let fx = target[0] - eye[0];
    let fy = target[1] - eye[1];
    let fz = target[2] - eye[2];
    const fl = Math.hypot(fx, fy, fz) || 1;
    fx /= fl;
    fy /= fl;
    fz /= fl;

    // r = normalize(cross(f, up))
    let rx = fy * up[2] - fz * up[1];
    let ry = fz * up[0] - fx * up[2];
    let rz = fx * up[1] - fy * up[0];
    const rl = Math.hypot(rx, ry, rz) || 1;
    rx /= rl;
    ry /= rl;
    rz /= rl;

    // u = cross(r, f)
    const ux = ry * fz - rz * fy;
    const uy = rz * fx - rx * fz;
    const uz = rx * fy - ry * fx;

    const m = new Float32Array(16);
    m[0] = rx;  m[4] = ry;  m[8] = rz;   m[12] = -(rx * eye[0] + ry * eye[1] + rz * eye[2]);
    m[1] = ux;  m[5] = uy;  m[9] = uz;   m[13] = -(ux * eye[0] + uy * eye[1] + uz * eye[2]);
    m[2] = -fx; m[6] = -fy; m[10] = -fz; m[14] = fx * eye[0] + fy * eye[1] + fz * eye[2];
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

export function projectToCss(canvas, proj, view, pt) {
  if (!proj || !view) return null;
  const vp = Mat4.multiply(proj, view);
  const [x, y, z] = pt;
  const cx = vp[0] * x + vp[4] * y + vp[8] * z + vp[12];
  const cy = vp[1] * x + vp[5] * y + vp[9] * z + vp[13];
  const cw = vp[3] * x + vp[7] * y + vp[11] * z + vp[15];
  if (Math.abs(cw) < 1e-5) return null;
  const rect = canvas.getBoundingClientRect();
  return [
    ((cx / cw) * 0.5 + 0.5) * rect.width,
    (1 - ((cy / cw) * 0.5 + 0.5)) * rect.height,
  ];
}
