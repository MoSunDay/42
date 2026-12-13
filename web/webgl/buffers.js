/**
 * GPU buffer / VAO construction and disposal helpers for XianForge WebGL2.
 */

export function buildGrid(gl) {
  const pts = [];
  const n = 6;
  const step = 0.25;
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

export function buildGizmoBuf(gl) {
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

export function buildOverlayBuf(gl) {
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(384), gl.DYNAMIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
  gl.bindVertexArray(null);
  return { vao, vbo };
}

export function disposeGpuParts(gl, gpuParts) {
  for (const gp of gpuParts || []) {
    gl.deleteVertexArray(gp.vao);
    gl.deleteBuffer(gp.vboPos);
    gl.deleteBuffer(gp.vboNrm);
    gl.deleteBuffer(gp.vboCol);
    gl.deleteBuffer(gp.ebo);
  }
}

export function uploadIrParts(gl, ir) {
  const gpuParts = [];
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
    gpuParts.push({
      part,
      vao,
      vboPos,
      vboNrm,
      vboCol,
      ebo,
      count: part.faces.length,
    });
  }
  return gpuParts;
}
