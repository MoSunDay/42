#!/usr/bin/env python3
"""Pure-functional Headless Firefox E2E Acceptance Script for XianTier (0 `class`).

Spawns an isolated temporary `game-server` (temp Turso DB on ephemeral port, ZERO touch to live DB)
and drives headless Firefox via `geckodriver` through the pure-Rust WASM `egui-wgpu` XianTier flow:
  1. Register + CreateChar -> enter M01 live world (`1280x720`, CJK font loaded, 0 JS errors)
  2. Open authoritative NPC 「问道选星」 dialogue (`StarMansion` M02) -> verify 7 star options
  3. Switch & screenshot `1★ 戊-` (0宝石), `6★ 甲` (6级满安全宝石), `7★ 甲+` (燃魂10级满宝)
  4. Launch live interactive `7★ 甲+` Star Mansion battle -> verify live top star HUD badge,
     `active_battle_star == 7`, `active_battle_burn == True`, `active_battle_gem_level == 10`,
     and archive 4 screenshots into `target/e2e_shots/xiantier/`.
"""

from __future__ import annotations

import base64
import json
import os
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path
from typing import Any

for k in list(os.environ.keys()):
    if "proxy" in k.lower():
        del os.environ[k]

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = Path(os.environ.get("XM_E2E_SHOT_DIR", str(ROOT / "target/e2e_shots/xiantier")))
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
    return wd(
        gecko_url,
        "POST",
        f"/session/{sid}/execute/sync",
        {"script": script, "args": list(args)},
    )["value"]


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
    db_path = tmp_dir / "isolated_xiantier_e2e.sqlite"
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


def client_status(gecko_url: str, sid: str) -> dict[str, Any] | None:
    return js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengClient;
        if (!c || typeof c.egui_status_json !== 'function') return null;
        return {
          ws: c.transport_state(),
          egui: JSON.parse(c.egui_status_json()),
          tier: typeof c.challenge_tier_status_json === 'function'
            ? JSON.parse(c.challenge_tier_status_json()) : null,
        };
        """,
    )


def main() -> int:
    srv_port = pick_free_port()
    gecko_port = pick_free_port()
    gecko_url = f"http://127.0.0.1:{gecko_port}"

    with tempfile.TemporaryDirectory(prefix="xiantier_e2e_") as td_str:
        td = Path(td_str)
        srv_proc = start_isolated_server(srv_port, td)
        gecko_proc = start_geckodriver(gecko_port)
        sid = None
        try:
            sess = wd(
                gecko_url,
                "POST",
                "/session",
                {
                    "capabilities": {
                        "alwaysMatch": {
                            "browserName": "firefox",
                            "moz:firefoxOptions": {"args": ["-headless"], "prefs": {"webgl.force-enabled": True, "webgl.enable-webgl2": True, "layers.acceleration.force-enabled": True}},
                        }
                    }
                },
            )
            sid = sess["value"]["sessionId"]
            wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": 1280, "height": 806})
            time.sleep(0.35)
            wd(gecko_url, "POST", f"/session/{sid}/url", {"url": f"http://127.0.0.1:{srv_port}/"})
            js(
                gecko_url,
                sid,
                """
                window.__xtErrs = [];
                window.addEventListener('error', (e) => window.__xtErrs.push('ERR:' + e.message));
                window.addEventListener('unhandledrejection', (e) => window.__xtErrs.push('REJ:' + e.reason));
                """,
            )

            st = None
            for _ in range(100):
                st = client_status(gecko_url, sid)
                if st and st["ws"] == "Connected" and st["egui"].get("cjk_font_loaded"):
                    break
                time.sleep(0.25)
            if not (st and st["ws"] == "Connected" and st["egui"].get("cjk_font_loaded")):
                diag = js(gecko_url, sid, "return { errs: window.__xtErrs, title: document.title, body: (document.body?.innerText || '').slice(0, 400), hasClient: !!window.__xianmengClient };")
                raise AssertionError(f"WASM boot failed: st={st} diag={diag}")

            # 1. Register + CreateChar -> live world M01
            u = f"xt_{secrets.token_hex(3)}"
            p = secrets.token_hex(8)
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ Register: { username: arguments[0], password: arguments[1] } }));", u, p)
            for _ in range(50):
                s = client_status(gecko_url, sid)
                if s and s["egui"]["rust_auth_stage"] == "create":
                    break
                time.sleep(0.15)
            js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(JSON.stringify({ CreateChar: { name: '问道星君', class_id: 'tianjian' } }));")
            for _ in range(60):
                s = client_status(gecko_url, sid)
                if s and s["egui"]["rust_auth_stage"] == "world":
                    break
                time.sleep(0.2)
            assert s and s["egui"]["rust_auth_stage"] == "world", f"Failed entering world: {s}"
            time.sleep(0.45)

            # 2. Open authoritative 「问道选星」 dialogue for Star Mansion (M02)
            js(
                gecko_url,
                sid,
                """
                window.__xianmengClient.send_client_msg_json(JSON.stringify({
                  ChallengeTier: {
                    OpenDialogue: {
                      kind: 'star_mansion',
                      map_id: 'M02',
                      spawn_id: 0,
                      floor: null
                    }
                  }
                }));
                """,
            )
            st_offer = None
            for _ in range(50):
                st_offer = client_status(gecko_url, sid)
                if st_offer and st_offer["tier"] and st_offer["tier"]["offer_open"]:
                    break
                time.sleep(0.15)
            assert st_offer and st_offer["tier"]["offer_open"] and st_offer["tier"]["option_count"] == 7, f"Offer failed: {st_offer}"

            # 3. Switch 1★ 戊- / 6★ 甲 / 7★ 甲+ and capture real browser screenshots
            shots: dict[str, str] = {}
            for star_num, fname in [
                (1, "01_dialogue_1star_wu_minus.png"),
                (6, "02_dialogue_6star_jia.png"),
                (7, "03_dialogue_7star_jia_plus.png"),
            ]:
                ok = js(gecko_url, sid, "return window.__xianmengClient.select_challenge_star_tier(arguments[0]);", star_num)
                assert ok, f"select_challenge_star_tier({star_num}) returned false"
                time.sleep(0.35)
                cur = client_status(gecko_url, sid)
                assert cur and cur["tier"]["selected_star"] == star_num, f"star switch mismatch: {cur}"
                shots[f"star_{star_num}"] = save_shot(gecko_url, sid, fname)

            # 4. Launch live interactive 7★ 甲+ Star Mansion battle & verify top HUD badge + burn flag
            launched = js(gecko_url, sid, "return window.__xianmengClient.launch_selected_challenge(true);")
            assert launched, "launch_selected_challenge(true) returned false"
            st_bat = None
            for _ in range(60):
                st_bat = client_status(gecko_url, sid)
                if st_bat and st_bat["tier"]["in_battle"] and st_bat["tier"]["active_battle_star"] == 7:
                    break
                time.sleep(0.2)
            assert st_bat and st_bat["tier"]["in_battle"], f"Did not enter live battle: {st_bat}"
            assert st_bat["tier"]["active_battle_star"] == 7, f"Wrong battle star: {st_bat}"
            assert st_bat["tier"]["active_battle_burn"] is True, f"7★ burn not active: {st_bat}"
            assert st_bat["tier"]["active_battle_gem_level"] == 10, f"7★ gem_level != 10: {st_bat}"
            time.sleep(0.8)
            shots["battle_7star"] = save_shot(gecko_url, sid, "04_live_battle_7star_jia_plus_burn.png")

            errs = js(gecko_url, sid, "return window.__xtErrs || [];")
            assert not errs, f"Browser JS errors detected: {errs}"

            print(json.dumps({
                "ok": True,
                "shots": shots,
                "battle_tier": st_bat["tier"],
                "js_errors": errs,
            }, ensure_ascii=False, indent=2))
            return 0
        finally:
            if sid:
                try:
                    wd(gecko_url, "DELETE", f"/session/{sid}")
                except Exception:
                    pass
            srv_proc.terminate()
            gecko_proc.terminate()
            srv_proc.wait(timeout=5)
            gecko_proc.wait(timeout=5)


if __name__ == "__main__":
    sys.exit(main())
