/**
 * Thin facade for XianForge WebGL2 Toon + Ink-Outline 3D Renderer.
 * Exports the pure functional factory createXianWebGLEngine and a non-OOP
 * backwards-compatible XianWebGLEngine wrapper function.
 */

import { createXianWebGLEngine } from "./webgl/engine.js";

export { createXianWebGLEngine };

export function XianWebGLEngine(canvas, opts) {
  return createXianWebGLEngine(canvas, opts);
}
