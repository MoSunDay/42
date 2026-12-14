#!/usr/bin/env python3
"""Pure-functional Headless Firefox E2E Acceptance Script for XianRustUI TODO 6 (0 `class`).

Spawns an isolated temporary `game-server` (temp Turso DB on ephemeral port, ZERO touch to live DB)
and drives headless Firefox via `geckodriver` through the pure-Rust WASM `egui-wgpu` TODO 6 panels:
  1. Growth Workbench: Equipment/Burn, 36-Style Forge Workshop (procedural icons), 10-Slot Artifacts
  2. Unified Bag / Warehouse / Full-Category Market + Pinned Item Tooltip (procedural icons + badges)
  3. Social Hall: 10-Map Drop Codex & Quick Challenges, Guild War, Bing+ Free Market (`1280x720` & `1920x1080`)
  4. Asserts 0 JS errors, 0 unhandled rejections, CJK font loaded, declarative skins & icon textures cached.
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
    db_path = tmp_dir / "isolated_rustui_todo6.sqlite"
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


def client_status(gecko_url: str, sid: str) -> dict[str, Any]:
    return js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengClient;
        if (!c || typeof c.egui_status_json !== 'function') return null;
        return {
          ws: c.transport_state(),
          egui: JSON.parse(c.egui_status_json()),
          vw: window.innerWidth,
          vh: window.innerHeight,
        };
        """,
    )


def set_viewport(gecko_url: str, sid: str, width: int, height: int) -> None:
    wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": width, "height": height + 86})
    time.sleep(0.45)


def main() -> int:
    srv_port = pick_free_port()
    gecko_port = pick_free_port()
    gecko_url = f"http://127.0.0.1:{gecko_port}"

    with tempfile.TemporaryDirectory(prefix="xianrustui_todo6_") as td_str:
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
            assert st and st["ws"] == "Connected" and st["egui"].get("cjk_font_loaded"), f"WASM boot failed: {st}"

            u = f"growth_{secrets.token_hex(3)}"
            p = secrets.token_hex(8)
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ Register: { username: arguments[0], password: arguments[1] } }));", u, p)
            for _ in range(50):
                s = client_status(gecko_url, sid)
                if s and s["egui"]["rust_auth_stage"] == "create":
                    break
                time.sleep(0.15)
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ CreateChar: { name: '炼器宗师', class_id: 'xuanlei' } }));")
            for _ in range(60):
                s = client_status(gecko_url, sid)
                if s and s["egui"]["rust_auth_stage"] == "world":
                    break
                time.sleep(0.2)
            time.sleep(0.5)

            # 1. Growth Workbench: Equipment/Burn, 36-Style Forge Workshop, 10-Slot Artifacts
            js(gecko_url, sid, "window.__xianmengClient.open_rust_growth_panel('equip');")
            time.sleep(0.4)
            shot_g_equip = save_shot(gecko_url, sid, "todo6_01_growth_equip_1280x720.png")

            js(gecko_url, sid, "window.__xianmengClient.open_rust_growth_panel('forge');")
            time.sleep(0.45)
            shot_g_forge = save_shot(gecko_url, sid, "todo6_02_growth_forge_1280x720.png")

            js(gecko_url, sid, "window.__xianmengClient.open_rust_growth_panel('artifacts');")
            time.sleep(0.45)
            shot_g_art = save_shot(gecko_url, sid, "todo6_03_growth_artifacts_1280x720.png")
            js(gecko_url, sid, "window.__xianmengClient.close_rust_growth_panel();")

            # 2. Unified Bag + Pinned Item Tooltip + Full-Category Market
            js(
                gecko_url,
                sid,
                """
                const c = window.__xianmengClient;
                c.open_rust_bag_tab('bag');
                c.open_rust_item_inspect('[[item:Yi:gem_chiyang_lv07:七级赤阳宝石]]');
                """,
            )
            time.sleep(0.5)
            shot_bag = save_shot(gecko_url, sid, "todo6_04_bag_tooltip_1280x720.png")

            js(
                gecko_url,
                sid,
                """
                const c = window.__xianmengClient;
                c.close_rust_item_inspect();
                c.set_rust_bag_open(false);
                """,
            )

            # 3. Social Hall: 10-Map Drop Codex & Quick Challenges + Bing+ Free Market
            js(gecko_url, sid, "window.__xianmengClient.open_rust_social_panel('codex');")
            time.sleep(0.4)
            shot_codex = save_shot(gecko_url, sid, "todo6_05_social_codex_1280x720.png")

            js(gecko_url, sid, "window.__xianmengClient.open_rust_social_panel('market');")
            time.sleep(0.45)
            shot_mkt_720 = save_shot(gecko_url, sid, "todo6_06_social_market_1280x720.png")

            set_viewport(gecko_url, sid, 1920, 1080)
            time.sleep(0.45)
            shot_mkt_1080 = save_shot(gecko_url, sid, "todo6_07_social_market_1920x1080.png")

            st_final = client_status(gecko_url, sid)
            assert st_final["egui"]["item_icon_cache_len"] >= 5, f"Expected procedural item icons cached >= 5: {st_final}"
            assert st_final["egui"]["rust_ui_skins_loaded"] >= 14, f"Expected compiled UI skins >= 14: {st_final}"
            errs = js(gecko_url, sid, "return window.__rustUiErrs || [];")
            assert not errs, f"Browser JS errors detected: {errs}"
            print(
                json.dumps(
                    {
                        "ok": True,
                        "js_errors": errs,
                        "item_icon_cache_len": st_final["egui"]["item_icon_cache_len"],
                        "skins_loaded": st_final["egui"]["rust_ui_skins_loaded"],
                        "shots": [
                            shot_g_equip,
                            shot_g_forge,
                            shot_g_art,
                            shot_bag,
                            shot_codex,
                            shot_mkt_720,
                            shot_mkt_1080,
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
