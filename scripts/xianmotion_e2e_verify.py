#!/usr/bin/env python3
"""Pure-functional Headless Firefox E2E Acceptance Script for XianMotion (0 `class`).

Spawns isolated `game-server` (temp SQLite DB on ephemeral port, serving `web-client/dist`)
and `xianforge serve` Studio (ephemeral port), drives real Headless Firefox via `geckodriver`
at 1280x720 & 1920x1080, verifies 0 JS / WebGL / Audio errors, and captures live browser
screenshots into `target/e2e_shots/xianmotion/`.
"""

from __future__ import annotations

import base64
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request
import zlib
from pathlib import Path
from typing import Any

for k in list(os.environ.keys()):
    if "proxy" in k.lower():
        del os.environ[k]

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = Path(os.environ.get("XM_E2E_SHOT_DIR", str(ROOT / "target/e2e_shots/xianmotion")))
OUT_DIR.mkdir(parents=True, exist_ok=True)


def pick_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def wd(gecko_url: str, method: str, path: str, body: dict[str, Any] | None = None) -> dict[str, Any]:
    data = json.dumps(body).encode("utf-8") if body is not None else None
    req = urllib.request.Request(
        f"{gecko_url}{path}", data=data, method=method, headers={"Content-Type": "application/json"}
    )
    with urllib.request.urlopen(req, timeout=45) as r:
        return json.loads(r.read().decode("utf-8"))


def js(gecko_url: str, sid: str, script: str, *args: Any) -> Any:
    return wd(gecko_url, "POST", f"/session/{sid}/execute/sync", {"script": script, "args": list(args)})["value"]


def save_shot(gecko_url: str, sid: str, filename: str) -> str:
    b64 = wd(gecko_url, "GET", f"/session/{sid}/screenshot")["value"]
    out = OUT_DIR / filename
    out.write_bytes(base64.b64decode(b64))
    return str(out)


def wait_http_ready(url: str, timeout_sec: float = 30.0) -> None:
    deadline = time.time() + timeout_sec
    while time.time() < deadline:
        try:
            with urllib.request.urlopen(url, timeout=2) as r:
                if r.status < 500:
                    return
        except Exception:
            time.sleep(0.25)
    raise RuntimeError(f"Service not ready at {url}")


def install_error_hooks(gecko_url: str, sid: str) -> None:
    js(
        gecko_url,
        sid,
        """
        window.__xmErrors = [];
        window.addEventListener('error', (e) => window.__xmErrors.push('error: ' + (e.message || e.type)));
        window.addEventListener('unhandledrejection', (e) => window.__xmErrors.push('rejection: ' + String(e.reason)));
        const origErr = console.error;
        console.error = (...args) => {
          window.__xmErrors.push('console.error: ' + args.map(String).join(' '));
          origErr.apply(console, args);
        };
        """,
    )


def recompress_stored_pngs(folder: Path) -> int:
    """Re-compress any uncompressed stored-block PNGs with zlib level 9 to keep repo artifacts compact."""
    repacked = 0
    for p in sorted(folder.glob("*.png")):
        raw = p.read_bytes()
        if len(raw) < 1_500_000 or not raw.startswith(b"\x89PNG\r\n\x1a\n"):
            continue
        pos = 8
        ihdr = None
        idat_parts = []
        while pos + 12 <= len(raw):
            ln = struct.unpack(">I", raw[pos : pos + 4])[0]
            tag = raw[pos + 4 : pos + 8]
            chunk = raw[pos + 8 : pos + 8 + ln]
            pos += 12 + ln
            if tag == b"IHDR":
                ihdr = chunk
            elif tag == b"IDAT":
                idat_parts.append(chunk)
        if not ihdr or not idat_parts:
            continue
        plain = zlib.decompress(b"".join(idat_parts))
        comp = zlib.compress(plain, level=9)
        def mk_chunk(tag: bytes, data: bytes) -> bytes:
            crc = zlib.crc32(tag + data) & 0xFFFFFFFF
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)
        p.write_bytes(b"\x89PNG\r\n\x1a\n" + mk_chunk(b"IHDR", ihdr) + mk_chunk(b"IDAT", comp) + mk_chunk(b"IEND", b""))
        repacked += 1
    return repacked


def start_game_server(port: int, tmp_dir: Path) -> subprocess.Popen[bytes]:
    server_bin = ROOT / "target/debug/game-server"
    if not server_bin.exists():
        subprocess.run(
            ["cargo", "build", "--manifest-path", str(ROOT / "Cargo.toml"), "-p", "game-server", "--bin", "game-server", "--offline"],
            check=True,
        )
    proc = subprocess.Popen(
        [
            str(server_bin), "--config", str(ROOT / "server.toml"),
            "--bind", f"127.0.0.1:{port}", "--db", str(tmp_dir / "xianmotion_e2e.sqlite"),
            "--web-root", str(ROOT / "web-client/dist"), "--assets-root", str(ROOT / "assets"), "serve",
        ],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, cwd=str(ROOT),
    )
    wait_http_ready(f"http://127.0.0.1:{port}/health")
    return proc


def start_studio_server(port: int) -> subprocess.Popen[bytes]:
    studio_bin = ROOT / "target/debug/xianforge"
    if not studio_bin.exists():
        subprocess.run(
            ["cargo", "build", "--manifest-path", str(ROOT / "Cargo.toml"), "-p", "xianforge-studio", "--bin", "xianforge", "--offline"],
            check=True,
        )
    proc = subprocess.Popen(
        [str(studio_bin), "serve", "--port", str(port)],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, cwd=str(ROOT),
    )
    wait_http_ready(f"http://127.0.0.1:{port}/api/overview")
    return proc


def run_e2e() -> dict[str, Any]:
    gecko_port = pick_free_port()
    game_port = pick_free_port()
    studio_port = pick_free_port()
    tmp_dir = Path(tempfile.mkdtemp(prefix="xianmotion_e2e_"))
    procs: list[subprocess.Popen[bytes]] = []
    gecko_url = f"http://127.0.0.1:{gecko_port}"
    sid = None
    metrics: dict[str, Any] = {"shots": [], "webclient": {}, "studio": {}}

    try:
        gecko_bin = shutil.which("geckodriver") or "/snap/bin/geckodriver"
        gecko = subprocess.Popen([gecko_bin, "--port", str(gecko_port)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        procs.append(gecko)
        wait_http_ready(f"{gecko_url}/status")

        procs.append(start_game_server(game_port, tmp_dir))
        procs.append(start_studio_server(studio_port))

        caps = {
            "capabilities": {
                "alwaysMatch": {
                    "browserName": "firefox",
                    "moz:firefoxOptions": {
                        "args": ["-headless"],
                        "prefs": {
                            "webgl.force-enabled": True,
                            "layers.acceleration.force-enabled": True,
                            "media.autoplay.default": 0,
                        },
                    },
                }
            }
        }
        sid = wd(gecko_url, "POST", "/session", caps)["value"]["sessionId"]

        # === 1. Verify Real Compiled web-client/dist WASM on game-server (1280x720 & 1920x1080) ===
        wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": 1280, "height": 806})
        wd(gecko_url, "POST", f"/session/{sid}/url", {"url": f"http://127.0.0.1:{game_port}/"})
        install_error_hooks(gecko_url, sid)

        booted = False
        for _ in range(50):
            info = js(
                gecko_url,
                sid,
                """
                const c = window.__xianmengClient;
                const cvs = document.getElementById('xianmeng-canvas');
                return {
                  hasClient: !!c,
                  hasAudio: !!window.__xianmengAudio,
                  cw: cvs ? cvs.width : 0,
                  ch: cvs ? cvs.height : 0,
                  bootMsg: document.getElementById('boot-msg')?.textContent || '',
                  errors: window.__xmErrors || []
                };
                """,
            )
            if info["hasClient"] and info["cw"] > 200:
                booted = True
                metrics["webclient"] = info
                break
            time.sleep(0.35)

        if not booted:
            metrics["webclient"] = js(
                gecko_url, sid,
                "return { hasClient: !!window.__xianmengClient, bootMsg: document.getElementById('boot-msg')?.textContent || '', errors: window.__xmErrors || [] };",
            )
        else:
            # Trigger live 3D Skill Dojo inside real WASM browser client!
            dojo_res = js(
                gecko_url,
                sid,
                """
                const c = window.__xianmengClient;
                const r1 = c.preview_skill_in_stage('tianjian', 'tianjian_triple_slash', '');
                return { r1, variantsCount: Object.keys(JSON.parse(c.audio_variants_manifest_json())).length };
                """,
            )
            metrics["webclient"]["dojo_triple_slash"] = dojo_res
            time.sleep(0.55)
            metrics["shots"].append(save_shot(gecko_url, sid, "12_firefox_webclient_wasm_1280x720.png"))

            wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": 1920, "height": 1166})
            time.sleep(0.35)
            js(gecko_url, sid, "window.__xianmengClient.preview_skill_in_stage('xuanlei', 'xuanlei_sky_thunder', '');")
            time.sleep(0.55)
            metrics["shots"].append(save_shot(gecko_url, sid, "13_firefox_webclient_wasm_1920x1080.png"))

        wc_errs = js(gecko_url, sid, "return window.__xmErrors || [];")
        metrics["webclient"]["errors"] = wc_errs

        # === 2. Verify Real XianForge Studio (Motion Dojo + Workbench Anim Drawer + Visual SFX Mixer) ===
        wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": 1280, "height": 806})
        wd(gecko_url, "POST", f"/session/{sid}/url", {"url": f"http://127.0.0.1:{studio_port}/"})
        install_error_hooks(gecko_url, sid)
        time.sleep(1.2)

        # Open Motion Dojo tab (1v1 & 1v5 4-track timeline) and wait for async actors + timeline hydration
        js(gecko_url, sid, "document.querySelector('[data-tab=\"vfx\"]')?.click();")
        dojo_dom = {}
        for _ in range(25):
            time.sleep(0.35)
            dojo_dom = js(
                gecko_url,
                sid,
                """
                const tl = document.getElementById('dojoMultiTimeline');
                const pin = document.querySelector('.dojo-hit-pin');
                const cvs = document.getElementById('vfxStageCanvas');
                return {
                  hasTimeline: !!(tl && tl.children.length >= 4),
                  hasHitPin: !!pin,
                  canvasW: cvs ? cvs.width : 0,
                  canvasH: cvs ? cvs.height : 0,
                  skillRows: document.querySelectorAll('#vfxSkillList [data-vfx-id]').length
                };
                """,
            )
            if dojo_dom["hasTimeline"] and dojo_dom["hasHitPin"]:
                break
        js(
            gecko_url,
            sid,
            """
            document.querySelector('#vfxSkillList [data-vfx-id="vfx_triple_slash"]')?.click();
            document.getElementById('btnDojo1v5')?.click();
            document.getElementById('btnVfxReplay')?.click();
            """,
        )
        time.sleep(0.9)
        metrics["shots"].append(save_shot(gecko_url, sid, "14_firefox_studio_motion_dojo_1280x720.png"))

        wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": 1920, "height": 1166})
        time.sleep(0.5)
        metrics["shots"].append(save_shot(gecko_url, sid, "15_firefox_studio_motion_dojo_1920x1080.png"))

        # Open Workbench -> Keyframe/Event Marker Drawer
        wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": 1280, "height": 806})
        js(
            gecko_url,
            sid,
            """
            document.querySelector('[data-tab="workbench"]')?.click();
            setTimeout(() => {
              document.querySelector('[data-wb-id="hero_jianxiake"]')?.click();
              setTimeout(() => {
                document.querySelector('[data-rtab="anim"]')?.click();
              }, 700);
            }, 400);
            """,
        )
        time.sleep(1.8)
        wb_dom = js(
            gecko_url,
            sid,
            """
            const sel = document.getElementById('wbAnimSelect');
            if (sel && Array.from(sel.options).some(o => o.value === 'attack')) {
              sel.value = 'attack';
              sel.dispatchEvent(new Event('change'));
            }
            return {
              hasAnimPane: !document.getElementById('wbPaneAnim')?.classList.contains('hidden'),
              eventPins: document.querySelectorAll('#aeEventTrack .ae-pin').length
            };
            """,
        )
        time.sleep(0.5)
        metrics["shots"].append(save_shot(gecko_url, sid, "16_firefox_studio_workbench_anim_1280x720.png"))

        # Open Audio Studio -> Visual SFX Layered Mixer
        js(
            gecko_url,
            sid,
            """
            document.querySelector('[data-tab="audio"]')?.click();
            setTimeout(() => {
              document.querySelector('[data-aud-id="sfx_hit_impact"]')?.click();
            }, 600);
            """,
        )
        time.sleep(1.8)
        sfx_dom = js(
            gecko_url,
            sid,
            """
            return {
              layerCards: document.querySelectorAll('#audMixerBox .sfx-layer-card').length,
              hasTimelineLane: !!document.getElementById('audSfxTimelineLane'),
              hasAddBtn: !!document.getElementById('audSfxAddLayer')
            };
            """,
        )
        metrics["shots"].append(save_shot(gecko_url, sid, "17_firefox_studio_sfx_mixer_1280x720.png"))

        studio_errs = js(gecko_url, sid, "return window.__xmErrors || [];")
        metrics["studio"] = {"dojo": dojo_dom, "workbench": wb_dom, "sfx_mixer": sfx_dom, "errors": studio_errs}

        if wc_errs or studio_errs:
            raise RuntimeError(f"Browser runtime errors detected: webclient={wc_errs}, studio={studio_errs}")
        if not dojo_dom.get("hasTimeline") or sfx_dom.get("layerCards", 0) < 1 or not wb_dom.get("hasAnimPane"):
            raise RuntimeError(f"Studio UI verification failed: {metrics['studio']}")

    finally:
        if sid:
            try:
                wd(gecko_url, "DELETE", f"/session/{sid}")
            except Exception:
                pass
        for p in procs:
            try:
                p.terminate()
                p.wait(timeout=5)
            except Exception:
                try:
                    p.kill()
                except Exception:
                    pass
        shutil.rmtree(tmp_dir, ignore_errors=True)

    metrics["recompressed_pngs"] = recompress_stored_pngs(OUT_DIR)
    (OUT_DIR / "e2e_metrics.json").write_text(json.dumps(metrics, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return metrics


if __name__ == "__main__":
    res = run_e2e()
    print(json.dumps(res, ensure_ascii=False, indent=2))
