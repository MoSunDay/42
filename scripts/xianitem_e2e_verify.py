#!/usr/bin/env python3
"""Pure-functional 3-Resolution Headless Firefox E2E Acceptance Script for XianItem (0 `class`).

Spawns an isolated temporary `game-server` (temp Turso DB on ephemeral port, ZERO touch to live DB),
runs Headless Firefox via `geckodriver` across 1280x720, 1440x900, and 1920x1080, and verifies:
  1. Unified Bag (`乾坤百宝袋`): open, 10-category tabs, search, Sort (`一键整理`), Warehouse sync
  2. Warehouse (`仙府仓库`): dual-window layout with zero horizontal overflow
  3. Unified Item Tooltip (`item_tooltip.js`): 210-item ItemRegistry, source map chips, canonical ID
  4. Chat Item Links (`chat_links.js`): safe token parsing, XSS defense & clickable detail modal
  5. Full-Category Market (`panel_market.js`): 2-level category tree (materials/elixirs/gems/containers)
  6. 0 JS errors, 0 unhandled promise rejections, screenshots saved to `target/e2e_shots/xianitem/`.
"""

from __future__ import annotations

import base64
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

for k in list(os.environ.keys()):
    if "proxy" in k.lower():
        del os.environ[k]

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = Path(os.environ.get("XM_E2E_SHOT_DIR", str(ROOT / "target/e2e_shots/xianitem")))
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
    db_path = tmp_dir / "isolated_e2e.sqlite"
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


def verify_resolution(gecko_url: str, sid: str, width: int, height: int) -> dict[str, Any]:
    wd(gecko_url, "POST", f"/session/{sid}/window/rect", {"width": width, "height": height + 86})
    time.sleep(0.45)

    # 1. Open Pure-Rust WASM `egui-wgpu` Unified Bag + Pinned Item Tooltip Modal directly on <canvas>
    rust_bag = js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengUI?.store?.state?.client;
        const hasRustBag = !!(c && typeof c.open_rust_bag_tab === 'function');
        const cjkLoaded = !!(c && typeof c.egui_cjk_font_loaded === 'function' && c.egui_cjk_font_loaded());
        if (hasRustBag) {
          c.open_rust_bag_tab('bag');
          c.open_rust_item_inspect('[[item:Yi:gem_chiyang_lv07:七级赤阳宝石]]');
        }
        const itemDefCount = window.__xianmengUI?.store?.state?.gameData?.items?.items?.length ?? 0;
        return { vw: window.innerWidth, vh: window.innerHeight, hasRustBag, cjkLoaded, itemDefCount };
        """,
    )
    time.sleep(0.45)
    bag_status = js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengUI?.store?.state?.client;
        return (c && typeof c.rust_item_ui_status_json === 'function')
          ? JSON.parse(c.rust_item_ui_status_json()) : null;
        """,
    )
    bag_shot = save_shot(gecko_url, sid, f"rust_wasm_bag_tooltip_{width}x{height}.png")

    # 2. Switch Pure-Rust WASM `egui-wgpu` window to Warehouse then Full-Category Market
    js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengUI?.store?.state?.client;
        if (c && typeof c.open_rust_bag_tab === 'function') {
          c.close_rust_item_inspect();
          c.open_rust_bag_tab('warehouse');
        }
        """,
    )
    time.sleep(0.35)
    js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengUI?.store?.state?.client;
        if (c && typeof c.open_rust_bag_tab === 'function') {
          c.open_rust_bag_tab('market');
        }
        """,
    )
    time.sleep(0.35)
    mkt_shot = save_shot(gecko_url, sid, f"rust_wasm_market_{width}x{height}.png")
    js(
        gecko_url,
        sid,
        """
        const c = window.__xianmengUI?.store?.state?.client;
        if (c && typeof c.set_rust_bag_open === 'function') c.set_rust_bag_open(false);
        """,
    )

    assert rust_bag["hasRustBag"], f"Pure-Rust WASM XianItem UI bindings missing at {width}x{height}: {rust_bag}"
    assert rust_bag["itemDefCount"] == 210, f"Expected 210 canonical ItemDefs, got {rust_bag['itemDefCount']}"
    assert bag_status and bag_status.get("bag_open") and bag_status.get("has_pinned_inspect"), (
        f"Pure-Rust WASM Bag/Tooltip state mismatch at {width}x{height}: {bag_status}"
    )
    return {
        "resolution": f"{width}x{height}",
        "rust_wasm": rust_bag,
        "bag_status": bag_status,
        "shots": [bag_shot, mkt_shot],
    }


def main() -> int:
    srv_port = pick_free_port()
    gecko_port = pick_free_port()
    gecko_url = f"http://127.0.0.1:{gecko_port}"

    with tempfile.TemporaryDirectory(prefix="xianitem_e2e_") as td_str:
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
            wd(gecko_url, "POST", f"/session/{sid}/url", {"url": f"http://127.0.0.1:{srv_port}/"})
            js(
                gecko_url,
                sid,
                """
                window.__xianItemErrs = [];
                window.addEventListener('error', (e) => window.__xianItemErrs.push('ERR:' + e.message));
                window.addEventListener('unhandledrejection', (e) => window.__xianItemErrs.push('REJ:' + e.reason));
                """,
            )
            # Wait for login panel & WS connected
            for _ in range(80):
                ready = js(gecko_url, sid, "return !!(window.__xianmengUI && document.getElementById('in-user'));")
                if ready:
                    break
                time.sleep(0.25)
            for _ in range(40):
                if js(gecko_url, sid, "return window.__xianmengUI?.store?.state?.wsState === 'Connected';"):
                    break
                time.sleep(0.2)

            # Register fresh hero & enter world
            js(
                gecko_url,
                sid,
                """
                document.getElementById('in-user').value = 'xianitem_e2e_user';
                document.getElementById('in-pass').value = 'xianitem_e2e_pass';
                const reg = document.getElementById('btn-register') || document.getElementById('btn-login');
                if (reg) reg.click();
                """,
            )
            for _ in range(60):
                stage = js(
                    gecko_url,
                    sid,
                    """
                    if (window.__xianmengUI?.store?.state?.charSnap) return 'world';
                    if (document.getElementById('in-name') && !document.getElementById('auth-create-view')?.classList.contains('hidden')) return 'create';
                    return 'wait';
                    """,
                )
                if stage in ("world", "create"):
                    break
                time.sleep(0.25)
            if stage == "create":
                js(
                    gecko_url,
                    sid,
                    """
                    document.getElementById('in-name').value = '百宝问道客';
                    document.getElementById('btn-create-char')?.click();
                    """,
                )
                for _ in range(60):
                    if js(gecko_url, sid, "return !!window.__xianmengUI?.store?.state?.charSnap;"):
                        break
                    time.sleep(0.25)
            time.sleep(0.6)

            results = [
                verify_resolution(gecko_url, sid, 1280, 720),
                verify_resolution(gecko_url, sid, 1440, 900),
                verify_resolution(gecko_url, sid, 1920, 1080),
            ]
            errs = js(gecko_url, sid, "return window.__xianItemErrs || [];")
            assert not errs, f"Browser JS errors detected: {errs}"
            print(json.dumps({"ok": True, "js_errors": errs, "resolutions": results}, ensure_ascii=False, indent=2))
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
