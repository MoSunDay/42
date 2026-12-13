/**
 * 《仙盟斩道》 Minimal Pure-Functional Browser WASM Shell (zero JS `class`, zero DOM UI overlays).
 * Every game screen (Login, 3D Face Sculptor, Four-Sect Hall, World HUD, Minimap, Chat, Party 5×3,
 * Summon Pets, Battle Rail, Growth Workbench, Bag/Warehouse/Market) renders 100% inside Rust `egui-wgpu`.
 *
 * This thin shell strictly bridges browser platform primitives that WASM cannot access directly:
 * 1. Fullscreen HiDPI `<canvas>` sizing & WebGPU/WebGL2 boot
 * 2. Async Noto Sans CJK SC subset font upload & OS Chinese IME composition events
 * 3. Binary `/ws` reconnect timer & on-demand Tier-2 expansion map JSON streaming
 * 4. Off-main-thread WebAudio Worker synthesis & gesture unlock
 */

import { createWebAudioEngine } from "./audio_engine.js";

const createImeSink = () => {
  let el = document.getElementById("xm-egui-ime-sink");
  if (el) return el;
  el = document.createElement("input");
  el.id = "xm-egui-ime-sink";
  el.type = "text";
  el.autocomplete = "off";
  el.spellcheck = false;
  el.setAttribute("aria-label", "Rust UI 中文输入桥");
  Object.assign(el.style, {
    position: "fixed", left: "8px", top: "8px", width: "2px", height: "20px",
    opacity: "0", pointerEvents: "none", zIndex: "9999", border: "0",
    padding: "0", background: "transparent", color: "transparent", caretColor: "transparent",
  });
  document.body.appendChild(el);
  return el;
};

const createAudioBridge = (workerUrl) => {
  const engine = createWebAudioEngine({ workerUrl });
  let prewarmedBattle = false;

  const hydrateFromClient = (client) => {
    try {
      if (typeof client.audio_variants_manifest_json === "function") {
        engine.setVariantManifest(JSON.parse(client.audio_variants_manifest_json()));
      }
    } catch (_) {}
  };

  const prewarmForBattle = (client) => {
    try {
      if (typeof client.battle_prewarm_audio_manifest_json === "function") {
        engine.prewarmManifest(JSON.parse(client.battle_prewarm_audio_manifest_json()));
      }
    } catch (_) {}
  };

  const syncFrame = (client) => {
    const inBattle = Boolean(client.rust_battle_ui_active?.());
    if (inBattle && !prewarmedBattle) {
      prewarmedBattle = true;
      prewarmForBattle(client);
    } else if (!inBattle) {
      prewarmedBattle = false;
    }
    if (!engine.isUnlocked()) return;
    try {
      if (typeof client.desired_bgm_id === "function") {
        const bgmId = client.desired_bgm_id();
        if (bgmId) engine.setBgm(bgmId);
      }
    } catch (_) {}
    if (!inBattle) return;
    try {
      const raw = typeof client.take_pending_sfx_cues_json === "function"
        ? client.take_pending_sfx_cues_json()
        : client.take_pending_sfx_json();
      const cues = JSON.parse(raw);
      if (Array.isArray(cues) && cues.length > 0) {
        engine.playSfxBatch(cues);
      }
    } catch (_) {}
  };

  const bindUnlock = (client) => {
    hydrateFromClient(client);
    const unlock = () => {
      if (engine.isUnlocked()) return;
      engine.unlock();
      try { client.unlock_audio_on_gesture(); } catch (_) {}
      if (client.rust_battle_ui_active?.()) {
        prewarmedBattle = true;
        prewarmForBattle(client);
      }
    };
    window.addEventListener("pointerdown", unlock, { once: true });
    window.addEventListener("keydown", unlock, { once: true });
  };

  return Object.freeze({
    bindUnlock,
    syncFrame,
    engine,
    playSfx: (cue) => engine.playSfx(cue),
    isUnlocked: () => engine.isUnlocked(),
  });
};

const createMapStreamer = () => {
  const inflight = new Set();
  return (client) => {
    const mapId = client.current_map_id?.();
    if (!mapId) return;
    const gridId = client.map_grid_id_for_map?.(mapId);
    if (!gridId || client.has_map_loaded(gridId) || inflight.has(gridId)) return;
    inflight.add(gridId);
    fetch(`./maps/${gridId}.json`)
      .then((res) => (res.ok ? res.text() : null))
      .then((txt) => { if (txt) client.register_map_json(gridId, txt); })
      .catch(() => {})
      .finally(() => inflight.delete(gridId));
  };
};

const bindInputAndIme = (canvas, client) => {
  const imeInput = createImeSink();
  let composing = false;
  let canvasDrag = null; // null | "rotate" | "walk"
  let lastX = 0;

  const syncSize = () => {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(320, Math.floor(window.innerWidth * dpr));
    const h = Math.max(240, Math.floor(window.innerHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      client.resize(w, h);
    }
    const rect = canvas.getBoundingClientRect();
    const ppp = rect.width > 1 ? canvas.width / rect.width : dpr;
    client.set_egui_pixels_per_point(Math.max(0.5, Math.min(4, ppp || 1)));
  };
  syncSize();
  window.addEventListener("resize", syncSize);

  const toCanvasCss = (ev) => {
    const r = canvas.getBoundingClientRect();
    return [ev.clientX - r.left, ev.clientY - r.top, r.width || 1, r.height || 1];
  };

  canvas.addEventListener("pointermove", (ev) => {
    const [x, y, rw, rh] = toCanvasCss(ev);
    client.egui_pointer_move(x, y);
    if (canvasDrag === "rotate") {
      const dx = ev.clientX - lastX;
      if (Math.abs(dx) > 1) { client.rotate_login_showcase(dx * 0.72); lastX = ev.clientX; }
    } else if (canvasDrag === "walk" && !client.egui_wants_pointer()) {
      client.click_world_canvas(x / rw, y / rh, true);
    }
  });

  canvas.addEventListener("pointerdown", (ev) => {
    const [x, y, rw, rh] = toCanvasCss(ev);
    client.egui_pointer_button(x, y, ev.button, true);
    if (client.egui_wants_pointer() || ev.button !== 0) return;
    if (client.rust_battle_ui_active()) {
      client.pick_battle_unit(x / rw, y / rh);
    } else if (client.rust_auth_stage() === "create") {
      canvasDrag = "rotate";
      lastX = ev.clientX;
    } else if (client.rust_world_ui_active()) {
      canvasDrag = "walk";
      client.click_world_canvas(x / rw, y / rh, false);
    }
  });

  window.addEventListener("pointerup", (ev) => {
    canvasDrag = null;
    const [x, y] = toCanvasCss(ev);
    client.egui_pointer_button(x, y, ev.button, false);
  });

  canvas.addEventListener("pointerleave", () => client.egui_pointer_gone());

  canvas.addEventListener("wheel", (ev) => {
    if (client.egui_wants_pointer()) {
      client.egui_scroll(ev.deltaX, ev.deltaY);
      ev.preventDefault();
    } else if (client.rust_world_ui_active()) {
      client.zoom_camera(ev.deltaY > 0 ? 0.9 : -0.9);
      ev.preventDefault();
    }
  }, { passive: false });

  window.addEventListener("keydown", (ev) => {
    if (ev.altKey && (ev.key === "r" || ev.key === "R")) {
      client.set_rust_ui_diag_visible(!client.rust_ui_diag_visible());
      ev.preventDefault();
      return;
    }
    if (client.egui_wants_keyboard()) {
      if (composing || ev.isComposing) return;
      client.egui_key(ev.key, true, ev.ctrlKey, ev.shiftKey, ev.altKey, ev.metaKey);
      if (ev.key.length === 1 && !ev.ctrlKey && !ev.altKey && !ev.metaKey && document.activeElement !== imeInput) {
        client.egui_text(ev.key);
      }
      if (ev.key === "Backspace" || ev.key === "Tab" || ev.key === "Enter" || ev.key.startsWith("Arrow")) {
        ev.preventDefault();
      }
      return;
    }
    if (ev.key === "Escape") { client.close_top_rust_window(); return; }
    if (!client.rust_world_ui_active() || ev.ctrlKey || ev.altKey || ev.metaKey) return;
    const k = ev.key.toLowerCase();
    if (k === "b") client.set_rust_bag_open(!client.rust_bag_open());
    else if (k === "p") client.toggle_rust_pet_panel();
    else if (k === "u") client.toggle_rust_party_panel();
    else if (k === "m") client.toggle_rust_world_map();
    else if (k === "g") client.rust_growth_panel_open() ? client.close_rust_growth_panel() : client.open_rust_growth_panel("equip");
    else if (k === "k") client.rust_growth_panel_open() ? client.close_rust_growth_panel() : client.open_rust_growth_panel("talents");
    else if (k === "l") client.rust_social_panel_open() ? client.close_rust_social_panel() : client.open_rust_social_panel("guild");
  });

  window.addEventListener("keyup", (ev) => {
    if (client.egui_wants_keyboard() && !composing) {
      client.egui_key(ev.key, false, ev.ctrlKey, ev.shiftKey, ev.altKey, ev.metaKey);
    }
  });

  imeInput.addEventListener("compositionstart", () => { composing = true; client.egui_ime_preedit(""); });
  imeInput.addEventListener("compositionupdate", (ev) => { composing = true; client.egui_ime_preedit(ev.data || ""); });
  imeInput.addEventListener("compositionend", (ev) => {
    composing = false;
    client.egui_ime_commit(ev.data || imeInput.value || "");
    imeInput.value = "";
  });
  imeInput.addEventListener("input", () => {
    if (!composing && imeInput.value) { client.egui_text(imeInput.value); imeInput.value = ""; }
  });
  window.addEventListener("paste", (ev) => {
    if (!client.egui_wants_keyboard()) return;
    if (document.activeElement === imeInput) return;
    const text = ev.clipboardData?.getData("text");
    if (text) {
      client.egui_text(text);
      ev.preventDefault();
    }
  });

  return () => {
    if (!client.egui_wants_keyboard()) {
      if (document.activeElement === imeInput && !composing) imeInput.blur();
      return;
    }
    try {
      const rect = JSON.parse(client.egui_ime_rect_json());
      if (Array.isArray(rect) && rect.length === 4) {
        const cr = canvas.getBoundingClientRect();
        imeInput.style.left = `${Math.round(cr.left + rect[0])}px`;
        imeInput.style.top = `${Math.round(cr.top + rect[1] + rect[3])}px`;
      }
    } catch (_) {}
    if (document.activeElement !== imeInput) imeInput.focus({ preventScroll: true });
  };
};

/** Boot the 100% Pure-Rust WASM `wgpu + egui-wgpu` client on `#xianmeng-canvas`. */
export async function bootPureRustWasmClient({ audioWorkerUrl = "./audio_worker.js" } = {}) {
  const canvas = document.getElementById("xianmeng-canvas");
  const overlay = document.getElementById("boot-overlay");
  const msgEl = document.getElementById("boot-msg");
  const setMsg = (t) => { if (msgEl) msgEl.textContent = t; };

  try {
    setMsg("正在加载纯 Rust WASM 渲染与界面核心…");
    const mod = await import("./game_client.js");
    if (typeof mod.default === "function") await mod.default();

    setMsg("正在拉取纯文本声明式蓝图包与中文字体子集…");
    const [bundleRes, fontRes] = await Promise.all([
      fetch("./blueprints.bundle.json").catch(() => null),
      fetch("./fonts/xianmeng_cjk.otf").catch(() => null),
    ]);
    const bundleJson = bundleRes && bundleRes.ok ? await bundleRes.text() : null;
    const fontBuf = fontRes && fontRes.ok ? await fontRes.arrayBuffer() : null;

    setMsg("正在初始化 WebGPU / WebGL2 与 egui-wgpu 渲染管线…");
    const client = await mod.WasmBrowserClient.boot_on_canvas("xianmeng-canvas", bundleJson);
    if (fontBuf && fontBuf.byteLength > 64) client.load_egui_cjk_font(new Uint8Array(fontBuf));

    const wsProto = location.protocol === "https:" ? "wss:" : "ws:";
    const wsUrl = `${wsProto}//${location.host}/ws`;
    const connectWs = () => { try { client.connect_ws(wsUrl); } catch (_) {} };
    connectWs();

    const audio = createAudioBridge(audioWorkerUrl);
    audio.bindUnlock(client);
    const syncIme = bindInputAndIme(canvas, client);
    const checkMapStream = createMapStreamer();
    window.__xianmengClient = client;
    window.__xianmengAudio = audio.engine;

    if (overlay) overlay.classList.add("hidden");

    const t0 = performance.now();
    let lastPing = 0;
    let lastReconnect = t0;
    let prevWsState = "";
    const tick = (now) => {
      const st = client.transport_state();
      if (st === "Connected" && prevWsState !== "Connected") {
        lastPing = now;
        try { client.send_client_msg_json(JSON.stringify({ Ping: { client_time_ms: Math.floor(Date.now()) } })); } catch (_) {}
      } else if ((st === "Disconnected" || st.startsWith("Error")) && now - lastReconnect > 2500) {
        lastReconnect = now;
        connectWs();
      } else if (st === "Connected" && now - lastPing > 8000) {
        lastPing = now;
        try { client.send_client_msg_json(JSON.stringify({ Ping: { client_time_ms: Math.floor(Date.now()) } })); } catch (_) {}
      }
      prevWsState = st;

      try { client.poll_server_messages_json(); } catch (_) {}
      checkMapStream(client);
      try { client.render_frame((now - t0) * 0.001); syncIme(); } catch (_) {}

      audio.syncFrame(client);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  } catch (err) {
    setMsg(`纯 Rust WASM 客户端启动失败：${err}`);
  }
}
