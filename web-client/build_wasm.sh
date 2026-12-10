#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/web-client/dist"
mkdir -p "${OUT_DIR}"

echo "[1/4] Building game-client for wasm32-unknown-unknown (--profile wasm-release)..."
cargo build \
  --manifest-path "${ROOT_DIR}/Cargo.toml" \
  -p game-client \
  --lib \
  --target wasm32-unknown-unknown \
  --profile wasm-release \
  --offline

RAW_WASM="${ROOT_DIR}/target/wasm32-unknown-unknown/wasm-release/game_client.wasm"
cp "${RAW_WASM}" "${OUT_DIR}/game_client.wasm"

if command -v wasm-opt >/dev/null 2>&1; then
  echo "[2/4] Optimizing WASM binary with wasm-opt -Oz..."
  wasm-opt -Oz "${OUT_DIR}/game_client.wasm" -o "${OUT_DIR}/game_client.opt.wasm"
  mv "${OUT_DIR}/game_client.opt.wasm" "${OUT_DIR}/game_client.wasm"
else
  echo "[2/4] wasm-opt not installed; using rustc opt-level=z + LTO + strip=symbols output."
fi

if command -v wasm-bindgen >/dev/null 2>&1; then
  echo "[3/4] Generating ES module JS bindings via wasm-bindgen..."
  wasm-bindgen --target web --out-dir "${OUT_DIR}" "${OUT_DIR}/game_client.wasm"
else
  echo "[3/4] wasm-bindgen CLI not installed; copying raw WASM + HTML/Worker static shell."
fi

cp "${ROOT_DIR}/web-client/index.html" "${OUT_DIR}/index.html"
cp "${ROOT_DIR}/web-client/audio_worker.js" "${OUT_DIR}/audio_worker.js"

echo "[4/4] Packing single-file declarative blueprint bundle (< 100 KB gzip) & verifying size budget..."
python3 - <<'PY' "${ROOT_DIR}" "${OUT_DIR}"
import gzip, json, pathlib, sys

root = pathlib.Path(sys.argv[1])
out_dir = pathlib.Path(sys.argv[2])
assets = root / "assets"

visuals, maps, audios = {}, {}, {}
for p in sorted(assets.rglob("*")):
    if not p.is_file() or p.name.startswith("batch_"):
        continue
    rel = p.relative_to(assets).as_posix()
    text = p.read_text(encoding="utf-8")
    stem = p.stem
    if rel.startswith("maps/"):
        maps[stem] = text
    elif rel.startswith("audio/"):
        audios[stem] = text
    else:
        visuals[stem] = text

bundle = {
    "schema_version": 1,
    "total_blueprints": len(visuals) + len(maps) + len(audios),
    "fnv1a64_digest": "packed-by-build-wasm",
    "visuals": visuals,
    "maps": maps,
    "audios": audios,
}
bundle_bytes = json.dumps(bundle, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
(out_dir / "blueprints.bundle.json").write_bytes(bundle_bytes)
bundle_gz = gzip.compress(bundle_bytes, compresslevel=9)
(out_dir / "blueprints.bundle.json.gz").write_bytes(bundle_gz)

wasm_path = out_dir / "game_client_bg.wasm"
if not wasm_path.exists():
    wasm_path = out_dir / "game_client.wasm"
wasm_bytes = wasm_path.read_bytes()
wasm_gz = gzip.compress(wasm_bytes, compresslevel=9)
(out_dir / "game_client.wasm.gz").write_bytes(wasm_gz)

total_gz = len(wasm_gz) + len(bundle_gz)
print(f"Blueprint bundle : {len(bundle_bytes):>8} B raw | {len(bundle_gz):>7} B gzip ({len(bundle_gz)/1024:.1f} KiB) [budget < 100 KiB]")
print(f"WASM binary      : {len(wasm_bytes):>8} B raw | {len(wasm_gz):>7} B gzip ({len(wasm_gz)/1024/1024:.2f} MiB)")
print(f"Total transfer   : {total_gz:>8} B gzip ({total_gz/1024/1024:.2f} MiB) [budget < 3.00 MiB]")

assert len(bundle_gz) < 100 * 1024, f"Blueprint bundle gzip exceeded 100 KiB: {len(bundle_gz)}"
assert total_gz < 3 * 1024 * 1024, f"Total WASM + bundle gzip exceeded 3 MiB: {total_gz}"
PY
echo "WASM browser build & size budget checks PASSED!"
