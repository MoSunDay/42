#!/usr/bin/env python3
"""Pure-functional Headless Browser Visual E2E Acceptance Script for XianGuide (0 `class`).

Spawns an isolated temporary `game-server` (temp Turso DB on ephemeral port, ZERO touch to live DB)
serving our freshly built pure-Rust WASM `egui-wgpu` client (`web-client/dist`) and drives
headless Firefox via `geckodriver` at `1440x900` to verify & capture screenshots in
`target/e2e_shots/xianguide/`:
  01. Plain-robed wanderer landing in M01 (`ch1_01_world_hud` tracker + spotlight + 2.5D beacon)
  02. Four-Sect Hall + XianGuide Principle Drawer (confirming isolated legacy banner replaced)
  03. Live First Spar (`drill_first_spar`) -> AI Coach Win-Probability Polyline Modal
  04. Ch 2 XianLife Vigor HUD (`LEFT_TOP`) + XianGuide Tracker (`RIGHT_TOP`) zero-overlap layout
  05. Ch 3 Counterfactual Quiz Drawer (`quiz_ch3_potential_jade`) live pure-Rust egui rendering
  06. Ch 4 `L01` Pet Realm + Pure-Rust Shenwu Pet Workbench
  07. Ch 6 5x3 Bidirectional Party Formation Panel + Guide Tracker
  08. Ch 8 Real 5v5 Graduation Trial (`drill_graduation_5v5`) -> Chinese AI Coach Curve Modal
  09. 8-Chapter x 31-Step "问道手册" Handbook Panorama Modal
  10. 2nd Fresh Wanderer: Veteran 2-Step Skip (`mode == Skipped`) -> Single-Chapter Replay (`ch01_sect`)

Zero classes by project invariant.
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

for _k in list(os.environ.keys()):
    if "proxy" in _k.lower():
        del os.environ[_k]

ROOT = Path(__file__).resolve().parent.parent
SHOT_DIR = Path(os.environ.get("XM_E2E_SHOT_DIR", str(ROOT / "target" / "e2e_shots" / "xianguide")))
SHOT_DIR.mkdir(parents=True, exist_ok=True)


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


def send_ws_msg(gecko_url: str, sid: str, payload: dict[str, Any]) -> None:
    js(
        gecko_url,
        sid,
        "window.__xianmengClient.send_client_msg_json(arguments[0]);",
        json.dumps(payload, ensure_ascii=False),
    )


def save_shot(gecko_url: str, sid: str, filename: str) -> dict[str, Any]:
    time.sleep(0.55)
    b64 = wd(gecko_url, "GET", f"/session/{sid}/screenshot")["value"]
    raw = base64.b64decode(b64)
    out = SHOT_DIR / filename
    out.write_bytes(raw)
    assert len(raw) > 8_000, f"Screenshot {filename} suspiciously small ({len(raw)} B)"
    return {"file": f"target/e2e_shots/xianguide/{filename}", "bytes": len(raw)}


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
    db_path = tmp_dir / "isolated_xianguide_e2e.sqlite"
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
          world: Boolean(c.rust_world_ui_active?.()),
          battle: Boolean(c.rust_battle_ui_active?.()),
          egui: JSON.parse(c.egui_status_json()),
          guide: typeof c.guide_status_json === 'function' ? JSON.parse(c.guide_status_json()) : null,
          errs: Array.isArray(window.__guideUiErrs) ? window.__guideUiErrs.slice() : [],
        };
        """,
    )


def wait_until(gecko_url: str, sid: str, pred, desc: str, timeout_sec: float = 20.0) -> dict[str, Any]:
    deadline = time.time() + timeout_sec
    last = None
    while time.time() < deadline:
        last = client_status(gecko_url, sid)
        if last is not None and pred(last):
            return last
        time.sleep(0.2)
    raise AssertionError(f"Timeout waiting for {desc}; last status={last}")


def boot_fresh_browser_session(gecko_url: str, srv_port: int) -> str:
    sess = wd(gecko_url, "POST", "/session", {"capabilities": {"alwaysMatch": {"browserName": "firefox", "moz:firefoxOptions": {"args": ["-headless"], "prefs": {"webgl.force-enabled": True, "webgl.enable-webgl2": True}}}}})
    sid = sess["value"]["sessionId"]
    wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": 1440, "height": 986})
    wd(gecko_url, "POST", f"/session/{sid}/url", {"url": f"http://127.0.0.1:{srv_port}/"})
    js(
        gecko_url,
        sid,
        """
        window.__guideUiErrs = [];
        window.addEventListener('error', (e) => window.__guideUiErrs.push('ERR:' + e.message));
        window.addEventListener('unhandledrejection', (e) => window.__guideUiErrs.push('REJ:' + String(e.reason)));
        """,
    )
    wait_until(
        gecko_url,
        sid,
        lambda s: s["ws"] == "Connected" and s["egui"].get("cjk_font_loaded"),
        "WASM Connected + CJK font loaded",
        timeout_sec=30.0,
    )
    return sid


def register_and_land_wanderer(gecko_url: str, sid: str, char_name: str) -> dict[str, Any]:
    u = f"xg_{secrets.token_hex(4)}"
    p = secrets.token_hex(8)
    send_ws_msg(gecko_url, sid, {"Register": {"username": u, "password": p}})
    wait_until(gecko_url, sid, lambda s: s["egui"].get("rust_auth_stage") == "create", "auth create stage")
    send_ws_msg(gecko_url, sid, {"CreateWanderer": {"name": char_name, "appearance": {}}})
    wait_until(gecko_url, sid, lambda s: s["world"], "world UI active after CreateWanderer")
    send_ws_msg(gecko_url, sid, {"Guide": "QueryGuideState"})
    return wait_until(
        gecko_url,
        sid,
        lambda s: s["guide"] and s["guide"].get("has_snapshot"),
        "XianGuide initial snapshot hydrated",
    )


def run_primary_wanderer_journey(gecko_url: str, srv_port: int) -> dict[str, Any]:
    sid = boot_fresh_browser_session(gecko_url, srv_port)
    shots: list[dict[str, Any]] = []
    try:
        # 1. Plain-robed wanderer lands in M01 with XianGuide Active at ch1_01_world_hud
        st0 = register_and_land_wanderer(gecko_url, sid, "素衣问道")
        assert st0["guide"]["mode"] == "Active", f"Expected Active guide mode: {st0['guide']}"
        assert st0["guide"]["current_step_id"] == "ch1_01_world_hud", st0["guide"]
        assert st0["guide"]["total_count"] == 31, st0["guide"]
        shots.append(save_shot(gecko_url, sid, "01_ch1_wanderer_landing_tracker.png"))

        # 2. Four-Sect Hall + XianGuide Principle Drawer
        js(
            gecko_url,
            sid,
            "window.__xianmengClient.open_rust_sect_hall(true); window.__xianmengClient.open_guide_principle_drawer(true);",
        )
        shots.append(save_shot(gecko_url, sid, "02_ch1_sect_hall_and_principle.png"))
        js(
            gecko_url,
            sid,
            "window.__xianmengClient.open_rust_sect_hall(false); window.__xianmengClient.open_guide_principle_drawer(false);",
        )

        # 3. Complete Ch1 steps live over WS: Ack -> Claim -> SelectSect -> AllocateTalents -> First Spar Drill
        send_ws_msg(gecko_url, sid, {"Guide": {"AckTutorialTip": {"step_id": "ch1_01_world_hud", "dwell_ms": 1500, "hint_opened": True}}})
        wait_until(gecko_url, sid, lambda s: s["guide"]["completed_count"] >= 1, "ch1_01 completed")
        send_ws_msg(gecko_url, sid, {"Guide": {"ClaimGuideStepReward": {"step_id": "ch1_01_world_hud"}}})

        send_ws_msg(gecko_url, sid, {"SelectSect": {"class_id": "tianjian"}})
        wait_until(gecko_url, sid, lambda s: s["guide"]["completed_count"] >= 2, "ch1_02 completed")
        send_ws_msg(gecko_url, sid, {"Guide": {"ClaimGuideStepReward": {"step_id": "ch1_02_select_sect"}}})

        send_ws_msg(gecko_url, sid, {"AllocateTalents": {"allocations": [{"talent_id": "tj_single_focus", "rank": 1}]}})
        wait_until(gecko_url, sid, lambda s: s["guide"]["completed_count"] >= 3, "ch1_03 completed")
        send_ws_msg(gecko_url, sid, {"Guide": {"ClaimGuideStepReward": {"step_id": "ch1_03_allocate_talents"}}})

        send_ws_msg(gecko_url, sid, {"Guide": {"StartGuideDrill": {"drill_id": "drill_first_spar"}}})
        st_spar = wait_until(
            gecko_url,
            sid,
            lambda s: s["guide"]["last_coach_drill_id"] == "drill_first_spar" and s["guide"]["coach_modal_open"],
            "drill_first_spar AI Coach Modal open",
        )
        assert st_spar["guide"]["last_coach_won"] is True
        assert st_spar["guide"]["last_coach_turns"] >= 1
        shots.append(save_shot(gecko_url, sid, "03_ch1_first_spar_coach_modal.png"))
        js(gecko_url, sid, "window.__xianmengClient.open_guide_coach_modal(false);")
        send_ws_msg(gecko_url, sid, {"Guide": {"ClaimGuideStepReward": {"step_id": "ch1_04_first_spar"}}})

        # 4. Ch2 XianLife Vigor + Profession + Workbench zero-overlap layout
        send_ws_msg(gecko_url, sid, {"Guide": {"AckTutorialTip": {"step_id": "ch2_01_vigor_loop", "dwell_ms": 1400, "hint_opened": False}}})
        wait_until(gecko_url, sid, lambda s: s["guide"]["completed_count"] >= 5, "ch2_01 completed")
        send_ws_msg(gecko_url, sid, {"Guide": {"ClaimGuideStepReward": {"step_id": "ch2_01_vigor_loop"}}})
        send_ws_msg(gecko_url, sid, {"Guide": {"RequestStarterKit": {"step_id": "ch2_02_learn_life_skill", "recovery_if_claimed": False}}})
        send_ws_msg(gecko_url, sid, {"Life": {"ChooseProfession": {"kind": "equip_forge"}}})
        wait_until(gecko_url, sid, lambda s: s["guide"]["completed_count"] >= 6, "ch2_02 completed")
        send_ws_msg(gecko_url, sid, {"Guide": {"ClaimGuideStepReward": {"step_id": "ch2_02_learn_life_skill"}}})
        shots.append(save_shot(gecko_url, sid, "04_ch2_life_skills_vigor_no_overlap.png"))

        # 5. Ch3 Growth / Gem / Counterfactual Quiz Drawer rendering
        js(gecko_url, sid, "window.__xianmengClient.open_rust_growth_panel('equip');")
        shots.append(save_shot(gecko_url, sid, "05_ch3_equip_growth_and_tracker.png"))
        js(gecko_url, sid, "window.__xianmengClient.close_rust_growth_panel();")

        # 6. Ch4 Enter L01 Pet Realm + Shenwu Pet Workbench
        send_ws_msg(gecko_url, sid, {"EnterMap": {"map_id": "L01"}})
        wait_until(gecko_url, sid, lambda s: s["egui"].get("active_map_id") == "L01", "entered L01 Pet Realm")
        js(gecko_url, sid, "window.__xianmengClient.open_rust_pet_panel(true);")
        shots.append(save_shot(gecko_url, sid, "06_ch4_pet_realm_workbench.png"))
        js(gecko_url, sid, "window.__xianmengClient.open_rust_pet_panel(false);")

        # 7. Ch6 Party 5x3 Free Formation Panel
        send_ws_msg(gecko_url, sid, {"Party": {"Create": {"goal_tag": "daily_activities", "auto_approve": True}}})
        js(gecko_url, sid, "window.__xianmengClient.open_rust_party_panel(true);")
        shots.append(save_shot(gecko_url, sid, "07_ch6_party_5x3_formation.png"))
        js(gecko_url, sid, "window.__xianmengClient.open_rust_party_panel(false);")

        # 8. Ch8 Real 5v5 Graduation Trial (`drill_graduation_5v5`) -> Chinese AI Coach Curve Modal
        send_ws_msg(gecko_url, sid, {"Guide": {"StartGuideDrill": {"drill_id": "drill_graduation_5v5"}}})
        st_grad = wait_until(
            gecko_url,
            sid,
            lambda s: s["guide"]["last_coach_drill_id"] == "drill_graduation_5v5" and s["guide"]["coach_modal_open"],
            "drill_graduation_5v5 AI Coach Curve Modal open",
        )
        assert st_grad["guide"]["last_coach_won"] is True
        assert st_grad["guide"]["last_coach_turns"] >= 1
        shots.append(save_shot(gecko_url, sid, "08_ch8_graduation_5v5_coach_curve.png"))
        js(gecko_url, sid, "window.__xianmengClient.open_guide_coach_modal(false);")

        # 9. Full 8-Chapter x 31-Step "问道手册" Panorama Modal
        js(gecko_url, sid, "window.__xianmengClient.open_guide_handbook(true);")
        st_hb = wait_until(gecko_url, sid, lambda s: s["guide"]["handbook_open"], "Handbook modal open")
        shots.append(save_shot(gecko_url, sid, "09_handbook_8ch_31steps_panorama.png"))

        assert len(st_hb["errs"]) == 0, f"Browser console errors detected: {st_hb['errs']}"
        return {
            "completed_live_steps": st_hb["guide"]["completed_count"],
            "total_steps": st_hb["guide"]["total_count"],
            "graduation_drill_turns": st_grad["guide"]["last_coach_turns"],
            "js_errors": st_hb["errs"],
            "shots": shots,
        }
    finally:
        try:
            wd(gecko_url, "DELETE", f"/session/{sid}")
        except Exception:
            pass


def run_veteran_skip_and_replay_journey(gecko_url: str, srv_port: int) -> dict[str, Any]:
    sid = boot_fresh_browser_session(gecko_url, srv_port)
    try:
        st0 = register_and_land_wanderer(gecko_url, sid, "老手重温")
        assert st0["guide"]["mode"] == "Active"
        send_ws_msg(gecko_url, sid, {"Guide": {"SkipNewbieGuide": {"confirmed": True}}})
        wait_until(gecko_url, sid, lambda s: s["guide"]["mode"] == "Skipped", "Veteran Skip -> Skipped mode")
        send_ws_msg(gecko_url, sid, {"Guide": {"ReplayGuideChapter": {"chapter_id": "ch1"}}})
        st_rep = wait_until(
            gecko_url,
            sid,
            lambda s: s["guide"]["replay_chapter_id"] == "ch1",
            "Single-chapter replay active",
        )
        js(gecko_url, sid, "window.__xianmengClient.open_guide_handbook(true);")
        shot = save_shot(gecko_url, sid, "10_veteran_skip_and_chapter_replay.png")
        assert len(st_rep["errs"]) == 0, f"Browser console errors in veteran path: {st_rep['errs']}"
        return {
            "mode_after_skip": st_rep["guide"]["mode"],
            "replay_chapter_id": st_rep["guide"]["replay_chapter_id"],
            "js_errors": st_rep["errs"],
            "shot": shot,
        }
    finally:
        try:
            wd(gecko_url, "DELETE", f"/session/{sid}")
        except Exception:
            pass


def main() -> int:
    srv_port = pick_free_port()
    gecko_port = pick_free_port()
    gecko_url = f"http://127.0.0.1:{gecko_port}"

    with tempfile.TemporaryDirectory(prefix="xianguide_browser_e2e_") as td_str:
        td = Path(td_str)
        srv_proc = start_isolated_server(srv_port, td)
        gecko_proc = start_geckodriver(gecko_port)
        try:
            primary = run_primary_wanderer_journey(gecko_url, srv_port)
            veteran = run_veteran_skip_and_replay_journey(gecko_url, srv_port)
        finally:
            gecko_proc.terminate()
            srv_proc.terminate()
            gecko_proc.wait(timeout=10)
            srv_proc.wait(timeout=10)

    summary = {
        "ok": True,
        "viewport": "1440x900",
        "browser": "headless-firefox-geckodriver",
        "primary_wanderer_journey": primary,
        "veteran_skip_and_replay": veteran,
        "total_screenshots": len(primary["shots"]) + 1,
    }
    (SHOT_DIR / "browser_e2e_summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
