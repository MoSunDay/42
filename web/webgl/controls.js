/**
 * Interactive viewport camera orbit, wheel zoom, part pick, and 3D gizmo drag controls.
 */

export function hitTestGizmo(canvas, gizmoScreen, clientX, clientY) {
  if (!gizmoScreen) return null;
  const rect = canvas.getBoundingClientRect();
  const mx = clientX - rect.left;
  const my = clientY - rect.top;
  const o = gizmoScreen.origin;
  if (!o) return null;
  let bestAxis = null;
  let bestDist = 18;
  for (const axis of ["x", "y", "z"]) {
    const tip = gizmoScreen[axis];
    if (!tip) continue;
    // Distance from point (mx, my) to segment o -> tip
    const vx = tip[0] - o[0];
    const vy = tip[1] - o[1];
    const len2 = vx * vx + vy * vy;
    if (len2 < 9) continue;
    const t = Math.max(0.15, Math.min(1.15, ((mx - o[0]) * vx + (my - o[1]) * vy) / len2));
    const px = o[0] + t * vx;
    const py = o[1] + t * vy;
    const d = Math.hypot(mx - px, my - py);
    if (d < bestDist) {
      bestDist = d;
      bestAxis = axis;
    }
  }
  return bestAxis;
}

export function setupCanvasControls(engine) {
  let dragging = false;
  let lastX = 0;
  let lastY = 0;
  let moved = 0;
  let gizmoStartX = 0;
  let gizmoStartY = 0;
  let gizmoLastDelta = 0;

  engine.canvas.addEventListener("pointerdown", (e) => {
    const hitAxis = hitTestGizmo(engine.canvas, engine._gizmoScreen, e.clientX, e.clientY);
    if (hitAxis) {
      engine._activeAxis = hitAxis;
      gizmoStartX = e.clientX;
      gizmoStartY = e.clientY;
      gizmoLastDelta = 0;
      engine.canvas.setPointerCapture(e.pointerId);
      return;
    }
    dragging = true;
    lastX = e.clientX;
    lastY = e.clientY;
    moved = 0;
    engine.canvas.setPointerCapture(e.pointerId);
  });

  engine.canvas.addEventListener("pointermove", (e) => {
    if (engine._activeAxis && engine._gizmoScreen) {
      const o = engine._gizmoScreen.origin;
      const tip = engine._gizmoScreen[engine._activeAxis];
      if (!o || !tip) return;
      const ax = tip[0] - o[0];
      const ay = tip[1] - o[1];
      const alen = Math.hypot(ax, ay) || 1;
      const projPx = ((e.clientX - gizmoStartX) * ax + (e.clientY - gizmoStartY) * ay) / alen;
      const worldLen = engine._gizmoScreen.worldLen || 0.28;
      const totalDelta = (projPx / alen) * worldLen;
      const step = totalDelta - gizmoLastDelta;
      gizmoLastDelta = totalDelta;
      if (Math.abs(step) > 0.001 && engine.onGizmoDrag) {
        engine.onGizmoDrag(engine._activeAxis, step, false);
      }
      return;
    }
    if (!dragging) return;
    const dx = e.clientX - lastX;
    const dy = e.clientY - lastY;
    lastX = e.clientX;
    lastY = e.clientY;
    moved += Math.hypot(dx, dy);
    engine.yawDeg -= dx * 0.65;
    engine.pitchDeg = Math.max(-20, Math.min(75, engine.pitchDeg + dy * 0.5));
  });

  engine.canvas.addEventListener("pointerup", (e) => {
    if (engine._activeAxis) {
      const ax = engine._activeAxis;
      engine._activeAxis = null;
      if (engine.onGizmoDrag) engine.onGizmoDrag(ax, 0, true);
      return;
    }
    if (dragging && moved < 5 && engine.ir) {
      const hit = engine.pickPartAt(e.clientX, e.clientY);
      if (engine.onPickPart) engine.onPickPart(hit);
    }
    dragging = false;
  });

  engine.canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      engine.zoom = Math.max(0.45, Math.min(2.6, engine.zoom * (e.deltaY > 0 ? 1.08 : 0.92)));
    },
    { passive: false }
  );
}
