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
  wasm-bindgen --target web --remove-name-section --remove-producers-section --out-dir "${OUT_DIR}" "${OUT_DIR}/game_client.wasm"
else
  echo "[3/4] wasm-bindgen CLI not installed; copying raw WASM + HTML/Worker static shell."
fi

cp "${ROOT_DIR}/web-client/index.html" "${OUT_DIR}/index.html"
cp "${ROOT_DIR}/web-client/boot_shell.js" "${OUT_DIR}/boot_shell.js"
cp "${ROOT_DIR}/web-client/battle_cursors.js" "${OUT_DIR}/battle_cursors.js"
cp "${ROOT_DIR}/web-client/audio_engine.js" "${OUT_DIR}/audio_engine.js"
cp "${ROOT_DIR}/web-client/audio_worker.js" "${OUT_DIR}/audio_worker.js"
rm -rf "${OUT_DIR}/styles" "${OUT_DIR}/ui"
rm -rf "${OUT_DIR}/fonts"
if [[ -d "${ROOT_DIR}/web-client/fonts" ]]; then
  cp -R "${ROOT_DIR}/web-client/fonts" "${OUT_DIR}/fonts"
fi

echo "[4/4] Packing Tier-1 core blueprint bundle (< 100 KB gzip) + Tier-2 streamed map chunks & verifying size budget..."
python3 - <<'PY' "${ROOT_DIR}" "${OUT_DIR}"
import gzip, json, pathlib, sys

root = pathlib.Path(sys.argv[1])
out_dir = pathlib.Path(sys.argv[2])
assets = root / "assets"
maps_out = out_dir / "maps"
maps_out.mkdir(parents=True, exist_ok=True)

def fnv1a64(data: bytes) -> str:
    h = 0xcbf29ce484222325
    for b in data:
        h ^= b
        h = (h * 0x100000001b3) & 0xffffffffffffffff
    return f"{h:016x}"

visuals, maps, audios, ui_bps = {}, {}, {}, {}
streamed_manifest = []

for p in sorted(assets.rglob("*")):
    if not p.is_file() or p.name.startswith("batch_"):
        continue
    rel = p.relative_to(assets).as_posix()
    text = p.read_text(encoding="utf-8")
    raw_bytes = text.encode("utf-8")
    stem = p.stem
    if rel.startswith(("maps/biome_themes/", "materials/", "mesh_graphs/")):
        # Embedded directly into xianforge-core via include_str!; not a runtime visual blueprint.
        continue
    if rel.startswith("maps_ext/") and p.suffix == ".json":
        # Tier-2 On-Demand Streamed Expansion Maps: emitted as individual static + gzipped chunks (NOT in boot bundle!)
        (maps_out / f"{stem}.json").write_bytes(raw_bytes)
        gz_bytes = gzip.compress(raw_bytes, compresslevel=9)
        (maps_out / f"{stem}.json.gz").write_bytes(gz_bytes)
        streamed_manifest.append({
            "map_grid_id": stem,
            "tier": "on_demand_stream",
            "url": f"./maps/{stem}.json",
            "raw_bytes": len(raw_bytes),
            "gzip_bytes": len(gz_bytes),
            "fnv1a64": fnv1a64(raw_bytes),
        })
    elif rel.startswith("maps/") and p.suffix == ".json":
        # Tier-1 Core World Maps: included in boot bundle AND also published individually for direct lookup
        maps[stem] = text
        (maps_out / f"{stem}.json").write_bytes(raw_bytes)
        gz_bytes = gzip.compress(raw_bytes, compresslevel=9)
        (maps_out / f"{stem}.json.gz").write_bytes(gz_bytes)
        streamed_manifest.append({
            "map_grid_id": stem,
            "tier": "core_embedded",
            "url": f"./maps/{stem}.json",
            "raw_bytes": len(raw_bytes),
            "gzip_bytes": len(gz_bytes),
            "fnv1a64": fnv1a64(raw_bytes),
        })
    elif rel.startswith("audio/"):
        audios[stem] = text
    elif rel.startswith("ui/"):
        ui_bps[stem] = text
    else:
        visuals[stem] = text

bundle = {
    "schema_version": 2,
    "total_blueprints": len(visuals) + len(maps) + len(audios) + len(ui_bps),
    "fnv1a64_digest": "packed-by-build-wasm",
    "visuals": visuals,
    "maps": maps,
    "audios": audios,
    "ui": ui_bps,
}
bundle_bytes = json.dumps(bundle, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
(out_dir / "blueprints.bundle.json").write_bytes(bundle_bytes)
bundle_gz = gzip.compress(bundle_bytes, compresslevel=9)
(out_dir / "blueprints.bundle.json.gz").write_bytes(bundle_gz)

manifest_obj = {
    "schema_version": 2,
    "core_maps": sum(1 for m in streamed_manifest if m["tier"] == "core_embedded"),
    "streamed_expansion_maps": sum(1 for m in streamed_manifest if m["tier"] == "on_demand_stream"),
    "maps": streamed_manifest,
}
(out_dir / "maps_manifest.json").write_text(
    json.dumps(manifest_obj, ensure_ascii=False, indent=2) + "\n",
    encoding="utf-8",
)

wasm_path = out_dir / "game_client_bg.wasm"
if not wasm_path.exists():
    wasm_path = out_dir / "game_client.wasm"
wasm_bytes = wasm_path.read_bytes()
wasm_gz = gzip.compress(wasm_bytes, compresslevel=9)
(out_dir / "game_client.wasm.gz").write_bytes(wasm_gz)
if (out_dir / "game_client_bg.wasm").exists():
    (out_dir / "game_client_bg.wasm.gz").write_bytes(wasm_gz)

ui_raw = 0
ui_gz = 0
for p in sorted(out_dir.rglob("*")):
    if p.is_file() and p.suffix in {".html", ".css", ".js"}:
        raw = p.read_bytes()
        ui_raw += len(raw)
        ui_gz += len(gzip.compress(raw, compresslevel=9))

core_gz = len(wasm_gz) + len(bundle_gz)
total_gz = core_gz + ui_gz
print(f"Core blueprint   : {len(bundle_bytes):>8} B raw | {len(bundle_gz):>7} B gzip ({len(bundle_gz)/1024:.1f} KiB) [budget < 100 KiB]")
print(f"Map chunks       : {manifest_obj['core_maps']} core + {manifest_obj['streamed_expansion_maps']} on-demand streamed -> dist/maps_manifest.json")
print(f"Minimal shell    : {ui_raw:>8} B raw | {ui_gz:>7} B gzip ({ui_gz/1024:.1f} KiB)")
print(f"WASM binary      : {len(wasm_bytes):>8} B raw | {len(wasm_gz):>7} B gzip ({len(wasm_gz)/1024/1024:.2f} MiB)")
print(f"Core WASM+Bundle : {core_gz:>8} B gzip ({core_gz/1024/1024:.2f} MiB) [budget < 3.60 MiB]")
print(f"Total transfer   : {total_gz:>8} B gzip ({total_gz/1024/1024:.2f} MiB) [hard redline < 3.60 MiB]")

for req_id in ("pet_paopao", "pet_dahaigui", "pet_linghu", "pet_xiaoshenlong", "mob_rune_golem", "boss_five_peaks_demon", "mount_flying_sword", "npc_elder_taishang"):
    assert req_id in visuals, f"Required visual blueprint missing from bundle: {req_id}"
assert sum(1 for k in visuals if k.startswith("pet_")) >= 31, "Missing expanded pet_* blueprints in bundle"
assert len(bundle_gz) < 100 * 1024, f"Blueprint bundle gzip exceeded 100 KiB: {len(bundle_gz)}"
assert core_gz < int(3.60 * 1024 * 1024), f"Core WASM + bundle gzip exceeded 3.60 MiB: {core_gz}"
assert total_gz < int(3.60 * 1024 * 1024), f"Total WASM + bundle + minimal shell gzip exceeded 3.60 MiB: {total_gz}"
PY
echo "WASM browser build & size budget checks PASSED!"
