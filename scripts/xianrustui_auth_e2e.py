#!/usr/bin/env python3
"""Pure-functional Headless Firefox E2E Acceptance Script for XianRustUI TODO 4 (0 `class`).

Spawns an isolated temporary `game-server` (temp Turso DB on ephemeral port, ZERO touch to live DB)
and drives headless Firefox via `geckodriver` through the pure-Rust WASM `egui-wgpu` TODO 4 flow:
  1. Stage 1: Declarative Guofeng 9-slice Login/Register Modal (`1280x720`)
  2. Live binary `/ws` Register -> Stage 2: Plain-Robe 3D Wanderer Creator (full body + face closeup)
  3. Live binary `/ws` CreateWanderer -> In-Game Un-Sected Wanderer Guide Banner
  4. Four-Sect Initiation Hall Modal (`1280x720` & `1920x1080`) -> Live `SelectSect` closure
  5. Asserts 0 JS errors, 0 unhandled rejections, CJK font loaded, and declarative UI skins compiled.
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
    db_path = tmp_dir / "isolated_rustui_todo4.sqlite"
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


def click_canvas_css(gecko_url: str, sid: str, css_x: float, css_y: float) -> None:
    js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengClient;
        c.egui_pointer_move(arguments[0], arguments[1]);
        c.egui_pointer_button(arguments[0], arguments[1], 0, true);
        setTimeout(() => c.egui_pointer_button(arguments[0], arguments[1], 0, false), 45);
        """,
        css_x,
        css_y,
    )
    time.sleep(0.35)


def set_viewport(gecko_url: str, sid: str, width: int, height: int) -> None:
    wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": width, "height": height + 86})
    time.sleep(0.45)


def main() -> int:
    srv_port = pick_free_port()
    gecko_port = pick_free_port()
    gecko_url = f"http://127.0.0.1:{gecko_port}"

    with tempfile.TemporaryDirectory(prefix="xianrustui_todo4_") as td_str:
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

            # Wait for Pure-Rust WASM egui-wgpu client + CJK font + WS Connected
            st = None
            for _ in range(100):
                st = client_status(gecko_url, sid)
                if st and st["ws"] == "Connected" and st["egui"].get("cjk_font_loaded"):
                    break
                time.sleep(0.25)
            assert st and st["ws"] == "Connected" and st["egui"].get("cjk_font_loaded"), f"WASM boot timeout: {st}"
            time.sleep(0.5)
            st_login = client_status(gecko_url, sid)
            assert st_login["egui"]["rust_auth_stage"] == "login", f"Expected login stage: {st_login}"
            assert st_login["egui"]["rust_ui_skins_loaded"] >= 6, f"Expected compiled login skins: {st_login}"
            shot_login = save_shot(gecko_url, sid, "todo4_01_login_modal_1280x720.png")

            # Live binary /ws Register -> Stage 2 Plain-Robe 3D Wanderer Creator
            ephemeral_user = f"rustui_{secrets.token_hex(3)}"
            ephemeral_pass = secrets.token_hex(8)
            js(
                gecko_url,
                sid,
                "window.__xianmengClient.send_client_msg_json(JSON.stringify({ Register: { username: arguments[0], password: arguments[1] } }));",
                ephemeral_user,
                ephemeral_pass,
            )
            st_create = None
            for _ in range(60):
                st_create = client_status(gecko_url, sid)
                if st_create and st_create["egui"]["rust_auth_stage"] == "create":
                    break
                time.sleep(0.2)
            assert st_create and st_create["egui"]["rust_auth_stage"] == "create", f"Failed to enter create stage: {st_create}"
            time.sleep(0.55)
            st_create = client_status(gecko_url, sid)
            assert st_create["egui"]["rust_ui_skins_loaded"] >= 14, f"Expected creator UI skins >= 14: {st_create}"
            shot_creator_full = save_shot(gecko_url, sid, "todo4_02_creator_full_1280x720.png")

            # Interact on Stage 2: switch to female + closeup camera + turntable yaw via real canvas input
            vw = st_create["vw"]
            vh = st_create["vh"]
            click_canvas_css(gecko_url, sid, 224, vh * 0.5 - 102)
            click_canvas_css(gecko_url, sid, vw * 0.5 - 185, 37)
            js(gecko_url, sid, "window.__xianmengClient.rotate_login_showcase(18.0);")
            time.sleep(0.45)
            shot_creator_close = save_shot(gecko_url, sid, "todo4_03_creator_closeup_1280x720.png")

            # Live binary /ws CreateWanderer -> In-Game un-sected wanderer
            custom_app = {
                "gender": "female",
                "hair_style": "twin_buns",
                "hair_color": "#D6DEEC",
                "skin_tone": "#FDE4D0",
                "face_shape": "slender",
                "eye_style": "bright",
                "eye_color": "#6D3B8E",
                "brow_style": "gentle",
                "mouth_style": "smile",
                "face_width_pct": 96,
                "chin_length_pct": 102,
                "eye_scale_pct": 112,
                "eye_spacing_pct": 100,
                "brow_tilt_pct": 104,
                "lip_hue_idx": 2,
            }
            js(
                gecko_url,
                sid,
                "window.__xianmengClient.send_client_msg_json(JSON.stringify({ CreateWanderer: { name: arguments[0], appearance: arguments[1] } }));",
                "凌霜仙子",
                custom_app,
            )
            st_world = None
            for _ in range(60):
                st_world = client_status(gecko_url, sid)
                if st_world and st_world["egui"]["rust_auth_stage"] == "world":
                    break
                time.sleep(0.2)
            assert st_world and st_world["egui"]["rust_auth_stage"] == "world", f"Failed to enter world: {st_world}"
            time.sleep(0.6)
            shot_banner = save_shot(gecko_url, sid, "todo4_04_world_sect_banner_1280x720.png")

            # Open Four-Sect Initiation Hall modal at 1280x720 and 1920x1080
            js(gecko_url, sid, "window.__xianmengClient.open_rust_sect_hall(true);")
            time.sleep(0.45)
            st_sect = client_status(gecko_url, sid)
            assert st_sect["egui"]["rust_sect_hall_open"], f"Sect hall modal failed to open: {st_sect}"
            shot_sect_720 = save_shot(gecko_url, sid, "todo4_05_sect_hall_1280x720.png")

            set_viewport(gecko_url, sid, 1920, 1080)
            time.sleep(0.45)
            shot_sect_1080 = save_shot(gecko_url, sid, "todo4_06_sect_hall_1920x1080.png")

            # Live binary /ws SelectSect -> verify modal closes & cannot reopen once sect_chosen == true
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ SelectSect: { class_id: 'lingxu' } }));")
            for _ in range(40):
                st_after = client_status(gecko_url, sid)
                if st_after and not st_after["egui"]["rust_sect_hall_open"]:
                    break
                time.sleep(0.2)
            js(gecko_url, sid, "window.__xianmengClient.open_rust_sect_hall(true);")
            time.sleep(0.25)
            st_final = client_status(gecko_url, sid)
            assert not st_final["egui"]["rust_sect_hall_open"], f"Sect hall reopened after SelectSect: {st_final}"

            errs = js(gecko_url, sid, "return window.__rustUiErrs || [];")
            assert not errs, f"Browser JS errors detected: {errs}"
            print(
                json.dumps(
                    {
                        "ok": True,
                        "js_errors": errs,
                        "skins_loaded_login": st_login["egui"]["rust_ui_skins_loaded"],
                        "skins_loaded_creator": st_create["egui"]["rust_ui_skins_loaded"],
                        "skins_loaded_final": st_final["egui"]["rust_ui_skins_loaded"],
                        "ui_blueprints_catalog": st_final["egui"]["rust_ui_blueprints_catalog"],
                        "shots": [
                            shot_login,
                            shot_creator_full,
                            shot_creator_close,
                            shot_banner,
                            shot_sect_720,
                            shot_sect_1080,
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
