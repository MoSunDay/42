#!/usr/bin/env python3
"""Pure-functional Headless Firefox E2E Acceptance Script for XianRustUI TODO 5 (0 `class`).

Spawns an isolated temporary `game-server` (temp Turso DB on ephemeral port, ZERO touch to live DB)
and drives headless Firefox via `geckodriver` through the pure-Rust WASM `egui-wgpu` TODO 5 flow:
  1. 4-Corner World HUD (`1280x720`): interactive minimap, Hero+Pet frame, Guofeng dock, chat box
  2. Chinese IME composition commit + Enter send inside Pure-Rust Multi-Channel Chat Box
  3. 10-Map Teleport & Scene Directory Modal -> Live `/ws` teleport to PVP map (`M06`)
  4. 5-Member Party Finder & Active Party Free `5x3` Formation Board (`1280x720` & `1920x1080`)
  5. Asserts 0 JS errors, 0 unhandled rejections, CJK font loaded, and live state sync.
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
    db_path = tmp_dir / "isolated_rustui_todo5.sqlite"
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
    time.sleep(0.3)


def main() -> int:
    srv_port = pick_free_port()
    gecko_port = pick_free_port()
    gecko_url = f"http://127.0.0.1:{gecko_port}"

    with tempfile.TemporaryDirectory(prefix="xianrustui_todo5_") as td_str:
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

            # Register, create character & pledge Tianjian so we enter world with clean HUD
            u = f"world_{secrets.token_hex(3)}"
            p = secrets.token_hex(8)
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ Register: { username: arguments[0], password: arguments[1] } }));", u, p)
            for _ in range(50):
                s = client_status(gecko_url, sid)
                if s and s["egui"]["rust_auth_stage"] == "create":
                    break
                time.sleep(0.15)
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ CreateChar: { name: '青云道君', class_id: 'tianjian' } }));")
            st_world = None
            for _ in range(60):
                st_world = client_status(gecko_url, sid)
                if st_world and st_world["egui"]["rust_auth_stage"] == "world":
                    break
                time.sleep(0.2)
            assert st_world and st_world["egui"]["rust_auth_stage"] == "world", f"Failed entering world: {st_world}"
            time.sleep(0.55)

            # 1. Test Chinese IME input directly in Bottom-Left Pure-Rust Chat Box
            chat_before = client_status(gecko_url, sid)["egui"]["chat_entry_count"]
            vh = st_world["vh"]
            click_canvas_css(gecko_url, sid, 170, vh - 36)
            js(
                gecko_url,
                sid,
                """
                const c = window.__xianmengClient;
                c.egui_ime_preedit('仙盟');
                c.egui_ime_commit('仙盟斩道中文输入实测成功！');
                """,
            )
            time.sleep(0.2)
            click_canvas_css(gecko_url, sid, 352, vh - 36)
            time.sleep(0.35)
            st_after_chat = client_status(gecko_url, sid)
            assert st_after_chat["egui"]["chat_entry_count"] > chat_before, f"IME chat did not submit: {st_after_chat}"
            shot_hud = save_shot(gecko_url, sid, "todo5_01_world_hud_chat_ime_1280x720.png")

            # 2. Open 10-Map Teleport Modal & capture screenshot
            js(gecko_url, sid, "window.__xianmengClient.open_rust_world_map(true);")
            time.sleep(0.4)
            st_map = client_status(gecko_url, sid)
            assert st_map["egui"]["rust_world_map_open"], f"World map modal not open: {st_map}"
            shot_map_modal = save_shot(gecko_url, sid, "todo5_02_world_map_modal_1280x720.png")

            # Live binary /ws teleport to PVP map M06
            js(gecko_url, sid, "window.__xianmengClient.open_rust_world_map(false); window.__xianmengClient.send_client_msg_json(JSON.stringify({ EnterMap: { map_id: 'M06' } }));")
            st_pvp = None
            for _ in range(50):
                st_pvp = client_status(gecko_url, sid)
                if st_pvp and st_pvp["egui"]["active_map_id"] == "M06":
                    break
                time.sleep(0.2)
            assert st_pvp and st_pvp["egui"]["active_map_id"] == "M06", f"Teleport to M06 failed: {st_pvp}"
            time.sleep(0.45)
            shot_pvp = save_shot(gecko_url, sid, "todo5_03_pvp_map_hud_1280x720.png")

            # 3. Open Party Window (Solo Finder -> Create Live Party -> 5x3 Formation Board)
            js(gecko_url, sid, "window.__xianmengClient.open_rust_party_panel(true);")
            time.sleep(0.4)
            shot_party_solo = save_shot(gecko_url, sid, "todo5_04_party_solo_1280x720.png")

            js(
                gecko_url,
                sid,
                "window.__xianmengClient.send_client_msg_json(JSON.stringify({ Party: { Create: { goal_tag: 'star_mansion', auto_approve: true } } }));",
            )
            st_party = None
            for _ in range(50):
                st_party = client_status(gecko_url, sid)
                if st_party and st_party["egui"]["party_member_count"] >= 1:
                    break
                time.sleep(0.2)
            assert st_party and st_party["egui"]["party_member_count"] == 1, f"Party creation failed: {st_party}"
            time.sleep(0.45)
            shot_party_720 = save_shot(gecko_url, sid, "todo5_05_party_5x3_1280x720.png")

            set_viewport(gecko_url, sid, 1920, 1080)
            time.sleep(0.45)
            shot_party_1080 = save_shot(gecko_url, sid, "todo5_06_party_5x3_1920x1080.png")

            errs = js(gecko_url, sid, "return window.__rustUiErrs || [];")
            assert not errs, f"Browser JS errors detected: {errs}"
            print(
                json.dumps(
                    {
                        "ok": True,
                        "js_errors": errs,
                        "chat_entries": st_after_chat["egui"]["chat_entry_count"],
                        "teleported_map": st_pvp["egui"]["active_map_id"],
                        "party_members": st_party["egui"]["party_member_count"],
                        "skins_loaded": st_party["egui"]["rust_ui_skins_loaded"],
                        "shots": [
                            shot_hud,
                            shot_map_modal,
                            shot_pvp,
                            shot_party_solo,
                            shot_party_720,
                            shot_party_1080,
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
