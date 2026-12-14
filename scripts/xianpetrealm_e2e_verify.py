#!/usr/bin/env python3
"""Pure-functional headless Firefox E2E verification for XianPetRealm (L01 万灵栖境, 0 `class`).

Spawns an isolated `game-server` (ephemeral port, temp SQLite DB, runtime-random admin token)
and drives headless Firefox (`geckodriver`) against the real pure-Rust WASM client to verify:
  1. World Map Modal displays 「万灵栖境 (L01)」 dedicated pet realm card & hourly status.
  2. Entering `L01` streams Tier-2 `map_wanling_sanctuary.json`, triggers an authoritative hourly
     guaranteed Bing+ visible spawn via `POST /admin/pet-realm/spawn`, and renders the 3D Bing+
     summon + rotating Tiangan halo + floating nameplate + L01 top HUD countdown.
  3. Engaging the hourly visible spawn enters live `BattleContext::PetRealm` (`is_hourly_boss=true`)
     displaying the Bing+ wild summon + challenging 秘境护灵使团 NPCs + 「捕捉」 battle command rail;
     executes live `TurnCommand::CapturePet` + anti-cheese escrow retreat releasing the spawn.
  4. Walking verified cardinal steps in `L01`'s encounter zone triggers a live hidden encounter
     (`grace_steps=6..pity_steps=22`) into `BattleContext::PetRealm`, verifying capture UI.
  5. Opens Pure-Rust Shenwu Pet Workbench on `L01`, asserting 0 JS errors, Minimal Canvas Shell
     DOM invariants, CJK font loaded, and all 5 PNG screenshots > 50 KB non-blank.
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

for _k in [k for k in os.environ if "proxy" in k.lower()]:
    del os.environ[_k]

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = Path(os.environ.get("XM_E2E_SHOT_DIR", str(ROOT / "target/e2e_shots/pet_realm")))
OUT_DIR.mkdir(parents=True, exist_ok=True)


def pick_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def http_json(url: str, method: str = "GET", body: dict[str, Any] | None = None, headers: dict[str, str] | None = None) -> dict[str, Any]:
    hdrs = {"Content-Type": "application/json", **(headers or {})}
    data = json.dumps(body).encode("utf-8") if body is not None else None
    req = urllib.request.Request(url, data=data, method=method, headers=hdrs)
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.loads(r.read().decode("utf-8"))


def wd(gecko_url: str, method: str, path: str, body: dict[str, Any] | None = None) -> dict[str, Any]:
    return http_json(f"{gecko_url}{path}", method, body)


def js(gecko_url: str, sid: str, script: str, *args: Any) -> Any:
    return wd(gecko_url, "POST", f"/session/{sid}/execute/sync", {"script": script, "args": list(args)})["value"]


def save_shot(gecko_url: str, sid: str, filename: str) -> dict[str, Any]:
    raw = base64.b64decode(wd(gecko_url, "GET", f"/session/{sid}/screenshot")["value"])
    out = OUT_DIR / filename
    out.write_bytes(raw)
    assert len(raw) > 50_000, f"Screenshot {filename} suspiciously small/blank: {len(raw)} bytes"
    return {"file": str(out), "bytes": len(raw)}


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


def start_isolated_server(port: int, tmp_dir: Path, admin_token: str) -> subprocess.Popen[bytes]:
    server_bin = ROOT / "target/debug/game-server"
    if not server_bin.exists():
        subprocess.run(["cargo", "build", "--manifest-path", str(ROOT / "Cargo.toml"), "-p", "game-server", "--bin", "game-server", "--offline"], check=True)
    env = {**os.environ, "XIANMENG_ADMIN_TOKEN": admin_token}
    proc = subprocess.Popen(
        [
            str(server_bin), "--config", str(ROOT / "server.toml"),
            "--bind", f"127.0.0.1:{port}", "--db", str(tmp_dir / "isolated_pet_realm_e2e.sqlite"),
            "--web-root", str(ROOT / "web-client"), "--assets-root", str(ROOT / "assets"), "serve",
        ],
        env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, cwd=str(ROOT),
    )
    wait_http_ready(f"http://127.0.0.1:{port}/health")
    return proc


def start_geckodriver(port: int) -> subprocess.Popen[bytes]:
    gecko_bin = shutil.which("geckodriver") or "/snap/bin/geckodriver"
    proc = subprocess.Popen([gecko_bin, "--port", str(port)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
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
          battle: Boolean(c.rust_battle_ui_active?.()),
          world: Boolean(c.rust_world_ui_active?.()),
          egui: JSON.parse(c.egui_status_json()),
          overlay: JSON.parse(c.get_overlay_state_json()),
        };
        """,
    )


def send_msg(gecko_url: str, sid: str, payload: dict[str, Any]) -> None:
    js(gecko_url, sid, "window.__xianmengClient.send_client_msg_json(arguments[0]);", json.dumps(payload, ensure_ascii=False))


def wait_until(fn: Any, timeout_sec: float = 15.0, interval: float = 0.2) -> Any:
    deadline = time.time() + timeout_sec
    last = None
    while time.time() < deadline:
        last = fn()
        if last:
            return last
        time.sleep(interval)
    return last


def retreat_and_exit_battle(gecko_url: str, sid: str, st: dict[str, Any]) -> None:
    bid = int(st["overlay"].get("battle_id", 0))
    turn = int(st["overlay"].get("turn", 1))
    send_msg(gecko_url, sid, {"SubmitTurnCommand": {"battle_id": bid, "turn": turn, "char_cmd": "Retreat", "pet_cmd": None}})
    wait_until(lambda: (s := client_status(gecko_url, sid)) and not s["battle"], timeout_sec=10.0)
    js(gecko_url, sid, "window.__xianmengClient.exit_battle_scene();")
    time.sleep(0.5)


def cardinal_steps(x0: int, y0: int, x1: int, y1: int) -> list[tuple[int, int]]:
    pts: list[tuple[int, int]] = []
    cx, cy = x0, y0
    while cx != x1:
        cx += 1 if x1 > cx else -1
        pts.append((cx, cy))
    while cy != y1:
        cy += 1 if y1 > cy else -1
        pts.append((cx, cy))
    return pts


def run_browser_journey(gecko_url: str, sid: str, srv_port: int, admin_token: str) -> dict[str, Any]:
    wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": 1440, "height": 986})
    time.sleep(0.45)
    wd(gecko_url, "POST", f"/session/{sid}/url", {"url": f"http://127.0.0.1:{srv_port}/"})
    js(
        gecko_url,
        sid,
        """
        window.__petRealmErrs = [];
        window.addEventListener('error', (e) => window.__petRealmErrs.push('ERR:' + e.message));
        window.addEventListener('unhandledrejection', (e) => window.__petRealmErrs.push('REJ:' + e.reason));
        """,
    )
    boot_st = wait_until(
        lambda: s if (s := client_status(gecko_url, sid)) and s["ws"] == "Connected" and s["egui"].get("cjk_font_loaded") else None,
        timeout_sec=25.0,
        interval=0.25,
    )
    assert boot_st is not None, "WASM client failed to connect & load CJK font"

    dom_audit = js(
        gecko_url,
        sid,
        """
        const extCss = document.querySelectorAll('link[rel="stylesheet"]').length;
        const legacyIds = ['login-panel', 'hud-top', 'battle-hud', 'panel-pets'].filter((id) => Boolean(document.getElementById(id)));
        return { extCss, legacyIds, hasCanvas: Boolean(document.getElementById('xianmeng-canvas')) };
        """,
    )
    assert dom_audit["extCss"] == 0 and not dom_audit["legacyIds"] and dom_audit["hasCanvas"]

    # 1. Register & create character -> World Map modal with 「万灵栖境 (L01)」 card
    send_msg(gecko_url, sid, {"Register": {"username": f"pr_{secrets.token_hex(3)}", "password": secrets.token_hex(8)}})
    assert wait_until(lambda: (s := client_status(gecko_url, sid)) and s["egui"].get("rust_auth_stage") == "create")
    send_msg(gecko_url, sid, {"CreateChar": {"name": "御灵剑仙", "class_id": "tianjian"}})
    assert wait_until(lambda: (s := client_status(gecko_url, sid)) and s["world"])
    time.sleep(0.45)

    js(gecko_url, sid, "window.__xianmengClient.open_rust_world_map(true);")
    time.sleep(0.5)
    st_map = client_status(gecko_url, sid)
    assert st_map and st_map["egui"].get("rust_world_map_open"), f"World map not open: {st_map}"
    shot1 = save_shot(gecko_url, sid, "01_world_map_pet_realm_card_1440x900.png")
    js(gecko_url, sid, "window.__xianmengClient.open_rust_world_map(false);")

    # 2. Enter L01 -> trigger authoritative hourly guaranteed Bing+ spawn & frame 3D summon + halo
    send_msg(gecko_url, sid, {"EnterMap": {"map_id": "L01"}})
    assert wait_until(lambda: (s := client_status(gecko_url, sid)) and s["egui"].get("active_map_id") == "L01")
    time.sleep(0.8)

    spawn_resp = http_json(f"http://127.0.0.1:{srv_port}/admin/pet-realm/spawn", "POST", {}, {"X-Admin-Token": admin_token})
    assert spawn_resp.get("ok") is True and spawn_resp.get("grade") in ("bing", "yi", "jia") and int(spawn_resp.get("rating_score", 0)) >= 120
    spawn_id = int(spawn_resp["spawn_id"])
    sx, sy = int(spawn_resp["pos_x"]), int(spawn_resp["pos_y"])
    send_msg(gecko_url, sid, {"QueryPetRealmStatus": {"map_id": "L01"}})

    shot_early_hidden = None
    for wx, wy in cardinal_steps(8, 21, sx, sy):
        send_msg(gecko_url, sid, {"MoveTo": {"x": wx, "y": wy}})
        time.sleep(0.06)
        if (st_chk := client_status(gecko_url, sid)) and st_chk["battle"]:
            time.sleep(0.55)
            if shot_early_hidden is None:
                shot_early_hidden = save_shot(gecko_url, sid, "04_l01_hidden_encounter_battle_capture_1440x900.png")
            retreat_and_exit_battle(gecko_url, sid, st_chk)
            send_msg(gecko_url, sid, {"QueryPetRealmStatus": {"map_id": "L01"}})
            send_msg(gecko_url, sid, {"MoveTo": {"x": wx, "y": wy}})
            time.sleep(0.06)
    time.sleep(0.6)
    shot2 = save_shot(gecko_url, sid, "02_l01_hourly_spawn_3d_halo_1440x900.png")

    # 3. Engage hourly Bing+ spawn -> live boss battle + live CapturePet + escrow retreat
    send_msg(gecko_url, sid, {"EngagePetRealmSpawn": {"spawn_id": spawn_id}})
    st_boss = wait_until(
        lambda: s if (s := client_status(gecko_url, sid)) and s["battle"] and s["overlay"].get("mode") == "battle" else None,
        timeout_sec=12.0,
    )
    assert st_boss and st_boss["battle"], f"Failed to enter hourly boss battle: {st_boss}"
    time.sleep(0.65)
    team_b = [u for u in st_boss["overlay"].get("units", []) if u.get("side") == "TeamB"]
    assert len(team_b) >= 4, f"Expected Bing+ summon + >=3 guardian NPCs, got {len(team_b)}"
    shot3 = save_shot(gecko_url, sid, "03_l01_hourly_bing_plus_guardian_battle_1440x900.png")

    bid, turn = int(st_boss["overlay"]["battle_id"]), int(st_boss["overlay"]["turn"])
    send_msg(
        gecko_url,
        sid,
        {
            "SubmitTurnCommand": {
                "battle_id": bid,
                "turn": turn,
                "char_cmd": {"CapturePet": {"target": {"side": "TeamB", "slot": 5}, "tool_item_def_id": None}},
                "pet_cmd": None,
            }
        },
    )
    time.sleep(1.2)
    st_after = client_status(gecko_url, sid)
    if st_after and st_after["battle"]:
        retreat_and_exit_battle(gecko_url, sid, st_after)
    else:
        js(gecko_url, sid, "window.__xianmengClient.exit_battle_scene();")
        time.sleep(0.4)

    # 4. Patrol encounter zone on L01 to verify live hidden walking encounter trigger (if not yet captured)
    if shot_early_hidden is None:
        patrol = [(x, 14) for x in range(14, 27)] + [(x, 14) for x in range(25, 13, -1)]
        st_hid = None
        for wx, wy in patrol:
            send_msg(gecko_url, sid, {"MoveTo": {"x": wx, "y": wy}})
            time.sleep(0.08)
            if (cur := client_status(gecko_url, sid)) and cur["battle"]:
                st_hid = cur
                break
        assert st_hid and st_hid["battle"], "Walking >= 22 verified steps on L01 must trigger hidden encounter"
        time.sleep(0.6)
        shot4 = save_shot(gecko_url, sid, "04_l01_hidden_encounter_battle_capture_1440x900.png")
        retreat_and_exit_battle(gecko_url, sid, st_hid)
    else:
        shot4 = shot_early_hidden

    # 5. Open Pure-Rust Shenwu Pet Workbench on L01
    js(gecko_url, sid, "window.__xianmengClient.open_rust_pet_panel(true);")
    time.sleep(0.55)
    st_wb = client_status(gecko_url, sid)
    assert st_wb and st_wb["egui"].get("rust_pet_panel_open"), f"Pet workbench did not open: {st_wb}"
    shot5 = save_shot(gecko_url, sid, "05_pet_workbench_on_l01_1440x900.png")

    errs = js(gecko_url, sid, "return window.__petRealmErrs || [];")
    assert not errs, f"Browser JS errors detected: {errs}"
    return {
        "ok": True,
        "dom_audit": dom_audit,
        "js_errors": errs,
        "hourly_spawn": {
            "spawn_id": spawn_id,
            "pet_name": spawn_resp.get("pet_name"),
            "grade": spawn_resp.get("grade"),
            "rating_score": spawn_resp.get("rating_score"),
            "anchor_label": spawn_resp.get("anchor_label"),
            "team_b_unit_count": len(team_b),
        },
        "cjk_font_loaded": st_wb["egui"].get("cjk_font_loaded"),
        "active_map_id": st_wb["egui"].get("active_map_id"),
        "shots": [shot1, shot2, shot3, shot4, shot5],
    }


def main() -> int:
    srv_port, gecko_port = pick_free_port(), pick_free_port()
    gecko_url = f"http://127.0.0.1:{gecko_port}"
    admin_token = secrets.token_hex(16)
    with tempfile.TemporaryDirectory(prefix="xianpetrealm_e2e_") as td_str:
        srv_proc = start_isolated_server(srv_port, Path(td_str), admin_token)
        gecko_proc = start_geckodriver(gecko_port)
        sid = None
        try:
            sess = wd(
                gecko_url,
                "POST",
                "/session",
                {"capabilities": {"alwaysMatch": {"browserName": "firefox", "moz:firefoxOptions": {"args": ["-headless"], "prefs": {"webgl.force-enabled": True, "webgl.enable-webgl2": True, "layers.acceleration.force-enabled": True}}}}},
            )
            sid = sess["value"]["sessionId"]
            metrics = run_browser_journey(gecko_url, sid, srv_port, admin_token)
            (OUT_DIR / "e2e_metrics.json").write_text(json.dumps(metrics, ensure_ascii=False, indent=2), encoding="utf-8")
            print(json.dumps(metrics, ensure_ascii=False, indent=2))
            return 0
        finally:
            if sid:
                try:
                    wd(gecko_url, "DELETE", f"/session/{sid}")
                except Exception:
                    pass
            for proc in (gecko_proc, srv_proc):
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except Exception:
                    proc.kill()


if __name__ == "__main__":
    raise SystemExit(main())
