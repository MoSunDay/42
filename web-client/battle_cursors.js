/**
 * Pure-functional per-action battle targeting SVG cursors (zero JS `class`).
 * Maps Rust `desired_cursor_kind()` strings to custom high-contrast Guofeng action cursors.
 */

const makeSvgCursor = (svg, hx, hy, fallback) =>
  `url("data:image/svg+xml,${encodeURIComponent(svg)}") ${hx} ${hy}, ${fallback}`;

export const BATTLE_CURSORS = Object.freeze({
  default: "",
  battle_attack: makeSvgCursor(
    `<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 32 32'><path d='M3 3 L12 6 L24 18 L27 15 L29 17 L25 21 L29 25 L26 28 L22 24 L18 28 L16 26 L19 23 L7 11 Z' fill='#f8fafc' stroke='#1e1b2e' stroke-width='1.8' stroke-linejoin='round'/><path d='M5 5 L21 21' stroke='#ef4444' stroke-width='2.2' stroke-linecap='round'/><path d='M16 25 L25 16' stroke='#f5c451' stroke-width='3' stroke-linecap='round'/><circle cx='4' cy='4' r='2' fill='#fde047'/></svg>`,
    3, 3, "crosshair",
  ),
  battle_skill: makeSvgCursor(
    `<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 32 32'><circle cx='16' cy='16' r='12' fill='rgba(14,42,68,0.45)' stroke='#38bdf8' stroke-width='1.8' stroke-dasharray='4 2'/><path d='M16 2 L19.5 12.5 L30 16 L19.5 19.5 L16 30 L12.5 19.5 L2 16 L12.5 12.5 Z' fill='#7dd3fc' stroke='#0f172a' stroke-width='1.5' stroke-linejoin='round'/><circle cx='16' cy='16' r='3.2' fill='#fef08a' stroke='#0284c7' stroke-width='1.2'/></svg>`,
    16, 16, "crosshair",
  ),
  battle_medicine: makeSvgCursor(
    `<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 32 32'><rect x='12' y='3' width='8' height='4' rx='1.5' fill='#f5c451' stroke='#14332a' stroke-width='1.4'/><path d='M13 7 L19 7 L20 11 C25 13 26 20 23 25 C20 29 12 29 9 25 C6 20 7 13 12 11 Z' fill='#10b981' stroke='#0b2820' stroke-width='1.8'/><path d='M16 14 L16 24 M11 19 L21 19' stroke='#fefce8' stroke-width='2.8' stroke-linecap='round'/></svg>`,
    16, 16, "pointer",
  ),
  battle_artifact: makeSvgCursor(
    `<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 32 32'><polygon points='16,2 28,10 28,22 16,30 4,22 4,10' fill='#f5c451' stroke='#2b1b08' stroke-width='1.8' stroke-linejoin='round'/><polygon points='16,6 24,16 16,26 8,16' fill='#fef08a' stroke='#b45309' stroke-width='1.4'/><circle cx='16' cy='16' r='3' fill='#ffffff'/></svg>`,
    16, 16, "crosshair",
  ),
  battle_protect: makeSvgCursor(
    `<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 32 32'><path d='M16 3 L27 7 L26 17 C25 23 20.5 27 16 29 C11.5 27 7 23 6 17 L5 7 Z' fill='#38bdf8' stroke='#0f172a' stroke-width='1.8' stroke-linejoin='round'/><path d='M16 7 L23 10 L22 17 C21 21 18.5 23.5 16 25 C13.5 23.5 11 21 10 17 L9 10 Z' fill='#e0f2fe' stroke='#f5c451' stroke-width='1.4'/></svg>`,
    16, 16, "pointer",
  ),
  battle_capture: makeSvgCursor(
    `<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 32 32'><circle cx='16' cy='16' r='11.5' fill='rgba(76,29,149,0.28)' stroke='#c084fc' stroke-width='2.2'/><circle cx='16' cy='16' r='6' fill='none' stroke='#f5c451' stroke-width='1.6' stroke-dasharray='3 2'/><path d='M16 2 L16 8 M16 24 L16 30 M2 16 L8 16 M24 16 L30 16' stroke='#fef08a' stroke-width='2' stroke-linecap='round'/><circle cx='16' cy='16' r='2.2' fill='#ffffff'/></svg>`,
    16, 16, "crosshair",
  ),
});

export const createBattleCursorSync = (canvas) => {
  let lastKind = "";
  return (client) => {
    let kind = "default";
    try {
      if (typeof client.desired_cursor_kind === "function") {
        kind = client.desired_cursor_kind() || "default";
      }
    } catch (_) {}
    if (kind !== lastKind) {
      lastKind = kind;
      canvas.style.cursor = BATTLE_CURSORS[kind] ?? "";
    }
  };
};
