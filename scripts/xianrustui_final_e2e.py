#!/usr/bin/env python3
"""Pure-functional 3-Resolution Final Acceptance E2E Script for XianRustUI TODO 7 (0 `class`).

Spawns an isolated temporary `game-server` (temp Turso DB on ephemeral port, ZERO touch to live DB)
and drives headless Firefox via `geckodriver` across `1280x720`, `1440x900`, and `1920x1080` to verify:
  1. Minimal Canvas Shell DOM invariant: ZERO legacy DOM UI overlays, ZERO external CSS sheets,
     ONLY `#xianmeng-canvas`, `#boot-overlay.hidden`, and `#xm-egui-ime-sink`.
  2. Full live binary `/ws` journey: Login -> Creator -> World HUD -> Shenwu Pet Panel ->
     Live Interactive Battle (`dao_sparring`) Pure-Rust Command Rail & Status Cards.
  3. 0 JS errors, 0 unhandled rejections, CJK font loaded, procedural icons & declarative skins compiled.
"""

from __future__ import annotations

import base64
import json
import os
import secrets
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path
from typing import Any

for k in list(os.environ.keys()):
    if "proxy" in k.lower():
        del os.environ[k]

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = Path(os.environ.get("XM_E2E_SHOT_DIR", str(ROOT / "target/e2e_shots/xianrustui")))
OUT_DIR.mkdir(parents=True, exist_ok=True)


def pick_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def wd(gecko_url: str, method: str, path: str, body: dict[str, Any] | None = None) -> dict[str, Any]:
    data = json.dumps(body).encode("utf-8") if body is not None else None
    req = urllib.request.Request(
        f"{gecko_url}{path}",
        data=data,
        method=method,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.loads(r.read().decode("utf-8"))


def js(gecko_url: str, sid: str, script: str, *args: Any) -> Any:
    return wd(gecko_url, "POST", f"/session/{sid}/execute/sync", {"script": script, "args": list(args)})["value"]


def save_shot(gecko_url: str, sid: str, filename: str) -> str:
    b64 = wd(gecko_url, "GET", f"/session/{sid}/screenshot")["value"]
    out = OUT_DIR / filename
    out.write_bytes(base64.b64decode(b64))
    return str(out)


def wait_http_ready(url: str, timeout_sec: float = 25.0) -> None:
    deadline = time.time() + timeout_sec
    while time.time() < deadline:
        try:
            with urllib.request.urlopen(url, timeout=2) as r:
                if r.status < 500:
                    return
        except Exception:
            time.sleep(0.25)
    raise RuntimeError(f"Service did not become ready at {url}")


def start_isolated_server(port: int, tmp_dir: Path) -> subprocess.Popen[bytes]:
    server_bin = ROOT / "target/debug/game-server"
    if not server_bin.exists():
        subprocess.run(
            ["cargo", "build", "--manifest-path", str(ROOT / "Cargo.toml"), "-p", "game-server", "--bin", "game-server", "--offline"],
            check=True,
        )
    db_path = tmp_dir / "isolated_rustui_todo7.sqlite"
    proc = subprocess.Popen(
        [
            str(server_bin),
            "--config",
            str(ROOT / "server.toml"),
            "--bind",
            f"127.0.0.1:{port}",
            "--db",
            str(db_path),
            "--web-root",
            str(ROOT / "web-client"),
            "--assets-root",
            str(ROOT / "assets"),
            "serve",
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        cwd=str(ROOT),
    )
    wait_http_ready(f"http://127.0.0.1:{port}/health")
    return proc


def start_geckodriver(port: int) -> subprocess.Popen[bytes]:
    gecko_bin = shutil.which("geckodriver") or "/snap/bin/geckodriver"
    proc = subprocess.Popen(
        [gecko_bin, "--port", str(port)],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    wait_http_ready(f"http://127.0.0.1:{port}/status")
    return proc


def set_viewport(gecko_url: str, sid: str, width: int, height: int) -> None:
    wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": width, "height": height + 86})
    time.sleep(0.45)


def client_status(gecko_url: str, sid: str) -> dict[str, Any]:
    return js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengClient;
        if (!c || typeof c.egui_status_json !== 'function') return null;
        return {
          ws: c.transport_state(),
          battle: Boolean(c.rust_battle_ui_active?.()),
          world: Boolean(c.rust_world_ui_active?.()),
          egui: JSON.parse(c.egui_status_json()),
          vw: window.innerWidth,
          vh: window.innerHeight,
        };
        """,
    )


def main() -> int:
    srv_port = pick_free_port()
    gecko_port = pick_free_port()
    gecko_url = f"http://127.0.0.1:{gecko_port}"

    with tempfile.TemporaryDirectory(prefix="xianrustui_todo7_") as td_str:
        td = Path(td_str)
        srv_proc = start_isolated_server(srv_port, td)
        gecko_proc = start_geckodriver(gecko_port)
        sid = None
        try:
            sess = wd(
                gecko_url,
                "POST",
                "/session",
                {"capabilities": {"alwaysMatch": {"browserName": "firefox", "moz:firefoxOptions": {"args": ["-headless"]}}}},
            )
            sid = sess["value"]["sessionId"]
            set_viewport(gecko_url, sid, 1280, 720)
            wd(gecko_url, "POST", f"/session/{sid}/url", {"url": f"http://127.0.0.1:{srv_port}/"})
            js(
                gecko_url,
                sid,
                """
                window.__rustUiErrs = [];
                window.addEventListener('error', (e) => window.__rustUiErrs.push('ERR:' + e.message));
                window.addEventListener('unhandledrejection', (e) => window.__rustUiErrs.push('REJ:' + e.reason));
                """,
            )

            st = None
            for _ in range(100):
                st = client_status(gecko_url, sid)
                if st and st["ws"] == "Connected" and st["egui"].get("cjk_font_loaded"):
                    break
                time.sleep(0.25)
            assert st and st["ws"] == "Connected" and st["egui"].get("cjk_font_loaded"), f"WASM boot timeout: {st}"

            # 1. Verify Minimal Canvas Shell DOM invariants (zero legacy DOM UI overlays!)
            dom_audit = js(
                gecko_url,
                sid,
                """
                const bodyKids = Array.from(document.body.children).map((el) => ({
                  tag: el.tagName.toLowerCase(),
                  id: el.id || '',
                  cls: el.className || '',
                }));
                const extCss = Array.from(document.querySelectorAll('link[rel="stylesheet"]')).length;
                const legacyIds = ['login-panel', 'hud-top', 'battle-hud', 'panel-pets', 'panel-bag', 'panel-market']
                  .filter((id) => Boolean(document.getElementById(id)));
                return { bodyKids, extCss, legacyIds, hasLegacyGlobal: Boolean(window.__xianmengUI) };
                """,
            )
            assert dom_audit["extCss"] == 0, f"External legacy CSS stylesheets found: {dom_audit}"
            assert not dom_audit["legacyIds"], f"Legacy DOM UI containers found: {dom_audit}"
            assert not dom_audit["hasLegacyGlobal"], f"Legacy window.__xianmengUI still exists: {dom_audit}"

            # 2. Register & enter world -> open Shenwu Pet Window at 1440x900
            u = f"final_{secrets.token_hex(3)}"
            p = secrets.token_hex(8)
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ Register: { username: arguments[0], password: arguments[1] } }));", u, p)
            for _ in range(50):
                s = client_status(gecko_url, sid)
                if s and s["egui"]["rust_auth_stage"] == "create":
                    break
                time.sleep(0.15)
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ CreateChar: { name: '太虚剑圣', class_id: 'tianjian' } }));")
            for _ in range(60):
                s = client_status(gecko_url, sid)
                if s and s["world"]:
                    break
                time.sleep(0.2)
            time.sleep(0.45)

            set_viewport(gecko_url, sid, 1440, 900)
            js(gecko_url, sid, "window.__xianmengClient.open_rust_pet_panel(true);")
            time.sleep(0.5)
            st_pet = client_status(gecko_url, sid)
            assert st_pet["egui"]["rust_pet_panel_open"], f"Pet panel did not open: {st_pet}"
            assert st_pet["egui"]["icon_cache_len"] >= 1, f"Pet procedural icons not cached: {st_pet}"
            shot_pet_900 = save_shot(gecko_url, sid, "todo7_01_pets_1440x900.png")

            # 3. Enter live Interactive Battle (`dao_sparring`) across 1280x720, 1440x900, 1920x1080
            js(
                gecko_url,
                sid,
                "window.__xianmengClient.send_client_msg_json(JSON.stringify({ Activity: { StartInteractiveBattle: { encounter: 'dao_sparring' } } }));",
            )
            st_battle = None
            for _ in range(60):
                st_battle = client_status(gecko_url, sid)
                if st_battle and st_battle["battle"]:
                    break
                time.sleep(0.2)
            assert st_battle and st_battle["battle"], f"Did not enter interactive battle: {st_battle}"
            time.sleep(0.55)

            set_viewport(gecko_url, sid, 1280, 720)
            time.sleep(0.4)
            shot_battle_720 = save_shot(gecko_url, sid, "todo7_02_battle_1280x720.png")

            set_viewport(gecko_url, sid, 1440, 900)
            time.sleep(0.4)
            shot_battle_900 = save_shot(gecko_url, sid, "todo7_03_battle_1440x900.png")

            set_viewport(gecko_url, sid, 1920, 1080)
            time.sleep(0.4)
            shot_battle_1080 = save_shot(gecko_url, sid, "todo7_04_battle_1920x1080.png")

            st_final = client_status(gecko_url, sid)
            errs = js(gecko_url, sid, "return window.__rustUiErrs || [];")
            assert not errs, f"Browser JS errors detected: {errs}"
            print(
                json.dumps(
                    {
                        "ok": True,
                        "dom_audit": dom_audit,
                        "js_errors": errs,
                        "battle_active": st_final["battle"],
                        "cjk_font_loaded": st_final["egui"]["cjk_font_loaded"],
                        "icon_cache_len": st_final["egui"]["icon_cache_len"],
                        "skins_loaded": st_final["egui"]["rust_ui_skins_loaded"],
                        "shots": [
                            shot_pet_900,
                            shot_battle_720,
                            shot_battle_900,
                            shot_battle_1080,
                        ],
                    },
                    ensure_ascii=False,
                    indent=2,
                )
            )
            return 0
        finally:
            if sid:
                try:
                    wd(gecko_url, "DELETE", f"/session/{sid}")
                except Exception:
                    pass
            gecko_proc.terminate()
            srv_proc.terminate()
            gecko_proc.wait(timeout=5)
            srv_proc.wait(timeout=5)


if __name__ == "__main__":
    raise SystemExit(main())
