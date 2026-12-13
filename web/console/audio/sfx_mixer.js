/**
 * Pure-functional Visual SFX Layered Mixer & Draggable Layer Timeline for XianForge Audio Studio.
 * Supports all 18 Rust DSP / Guofeng SFX layer types, RBJ Biquad filters, ADSR envelopes,
 * interactive add/delete/reorder, drag-to-offset delay bar, and lossless YAML write-back.
 */

import { state, $, escapeHtml } from "../state.js";

export const SFX_LAYER_TYPES = [
  { id: "sub_boom", label: "低频胸击 (sub_boom)", color: "#ef4444" },
  { id: "transient_crack", label: "瞬态锐裂 (transient_crack)", color: "#f59e0b" },
  { id: "wind_whoosh", label: "风刃破空 (wind_whoosh)", color: "#38bdf8" },
  { id: "noise_burst", label: "脉冲爆噪 (noise_burst)", color: "#60a5fa" },
  { id: "sweep", label: "扫频音弧 (sweep)", color: "#a855f7" },
  { id: "bell_modal", label: "模态钟鸣 (bell_modal)", color: "#fbbf24" },
  { id: "pluck", label: "弹拨弦音 (pluck)", color: "#34d399" },
  { id: "impact", label: "堂鼓重击 (impact)", color: "#f43f5e" },
  { id: "chime_arp", label: "五声玉磬琶音 (chime_arp)", color: "#2dd4bf" },
  { id: "gong", label: "大锣余震 (gong)", color: "#eab308" },
  { id: "dizi", label: "竹笛清啸 (dizi)", color: "#4ade80" },
  { id: "xiao", label: "洞箫幽鸣 (xiao)", color: "#22d3ee" },
  { id: "muyu", label: "木鱼禅敲 (muyu)", color: "#fb923c" },
  { id: "bell", label: "梵钟悠鸣 (bell)", color: "#fcd34d" },
  { id: "guzheng", label: "古筝清拨 (guzheng)", color: "#10b981" },
  { id: "pipa", label: "琵琶轮指 (pipa)", color: "#ec4899" },
  { id: "guqin", label: "古琴泛音 (guqin)", color: "#818cf8" },
  { id: "pad", label: "仙气铺底 (pad)", color: "#c084fc" },
];

const TYPE_META = Object.fromEntries(SFX_LAYER_TYPES.map((t) => [t.id, t]));

export function createDefaultSfxLayer(type = "transient_crack") {
  const base = { type, delay: 0.0, duration: 0.22, gain: 0.75, pan: 0.0 };
  if (type === "sub_boom") return { ...base, duration: 0.24, start_hz: 95, end_hz: 36, drop_sec: 0.065, drive: 0.42, punch_click: 0.2 };
  if (type === "transient_crack") return { ...base, duration: 0.09, snap_ms: 10, center_hz: 3800, q: 2.2, ring_mod: 0.45, carrier_hz: 1480, mod_hz: 2093 };
  if (type === "wind_whoosh" || type === "noise_burst") return { ...base, duration: 0.28, cutoff_hz: 2200 };
  if (type === "sweep") return { ...base, duration: 0.3, start_hz: 880, end_hz: 220, waveform: "sine" };
  if (type === "chime_arp") return { ...base, duration: 0.5, root_midi: 74, notes: 5, scale: "pentatonic_gong", descending: false };
  if (type === "pluck") return { ...base, duration: 0.35, instrument: "guzheng", base_hz: 587.33, brightness: 0.78 };
  if (type === "bell_modal") return { ...base, duration: 0.45, base_hz: 880, brightness: 0.75 };
  if (type === "impact") return { ...base, duration: 0.22, base_hz: 135 };
  const defaults = { gong: 196, dizi: 784, xiao: 440, muyu: 520, bell: 330 };
  return { ...base, duration: 0.4, base_hz: defaults[type] || 440, brightness: 0.78, vibrato: 0.3 };
}

const num = (v, fb) => {
  const n = Number(v);
  return Number.isFinite(n) ? n : fb;
};
const r3 = (v) => Number(num(v, 0).toFixed(3));

function renderLayerTypeFields(ly) {
  const t = String(ly.type || "sweep").toLowerCase();
  const field = (cls, lbl, val, step = "1", min = "", max = "") =>
    `<label class="sfx-f"><span>${lbl}</span><input type="number" class="${cls}" value="${val}" step="${step}" ${min !== "" ? `min="${min}"` : ""} ${max !== "" ? `max="${max}"` : ""}></label>`;
  if (t === "sub_boom") {
    return [
      field("sfx-start-hz", "起始Hz", num(ly.start_hz, 95), 5, 25, 400),
      field("sfx-end-hz", "落点Hz", num(ly.end_hz, 36), 2, 20, 200),
      field("sfx-drop-sec", "下潜(s)", num(ly.drop_sec ?? ly.pitch_decay, 0.065), 0.005, 0.01, 0.5),
      field("sfx-drive", "饱和度", num(ly.drive ?? ly.saturation, 0.38), 0.05, 0, 1.5),
      field("sfx-punch", "瞬态击点", num(ly.punch_click, 0.18), 0.05, 0, 1.0),
    ].join("");
  }
  if (t === "transient_crack") {
    return [
      field("sfx-snap-ms", "脆裂ms", num(ly.snap_ms, 10), 1, 3, 40),
      field("sfx-center-hz", "中心Hz", num(ly.center_hz ?? ly.cutoff_hz, 3800), 100, 300, 14000),
      field("sfx-q", "Q值", num(ly.q, 2.2), 0.2, 0.4, 12),
      field("sfx-ring-mod", "金石环调", num(ly.ring_mod ?? ly.metal_mix, 0.45), 0.05, 0, 1),
      field("sfx-carrier-hz", "载波Hz", num(ly.carrier_hz, 1480), 40, 200, 8000),
      field("sfx-mod-hz", "调频Hz", num(ly.mod_hz, 2093), 40, 200, 10000),
    ].join("");
  }
  if (t === "wind_whoosh" || t === "noise_burst") {
    return field("sfx-cutoff-hz", "截止Hz", num(ly.cutoff_hz, 2200), 100, 120, 14000);
  }
  if (t === "sweep") {
    const wf = ly.waveform || "sine";
    const opts = ["sine", "tri", "saw", "square"]
      .map((w) => `<option value="${w}" ${wf === w ? "selected" : ""}>${w}</option>`)
      .join("");
    return [
      field("sfx-start-hz", "起始Hz", num(ly.start_hz, 880), 20, 25, 12000),
      field("sfx-end-hz", "结束Hz", num(ly.end_hz, 220), 20, 25, 12000),
      `<label class="sfx-f"><span>波形</span><select class="mini-select sfx-waveform">${opts}</select></label>`,
    ].join("");
  }
  if (t === "chime_arp") {
    const sc = ly.scale || "pentatonic_gong";
    const scOpts = ["pentatonic_gong", "pentatonic_shang", "pentatonic_jue", "pentatonic_zhi", "pentatonic_yu", "major", "minor"]
      .map((s) => `<option value="${s}" ${sc === s ? "selected" : ""}>${s}</option>`)
      .join("");
    return [
      field("sfx-root-midi", "根音MIDI", num(ly.root_midi, 74), 1, 36, 96),
      field("sfx-notes", "音符数", num(ly.notes, 5), 1, 2, 12),
      `<label class="sfx-f"><span>音阶</span><select class="mini-select sfx-scale">${scOpts}</select></label>`,
      `<label class="ed-chk" style="font-size:11px;"><input type="checkbox" class="sfx-desc" ${ly.descending ? "checked" : ""}> 下行</label>`,
    ].join("");
  }
  if (t === "pluck") {
    const inst = ly.instrument || "guzheng";
    const instOpts = ["guzheng", "pipa", "guqin"]
      .map((k) => `<option value="${k}" ${inst === k ? "selected" : ""}>${k}</option>`)
      .join("");
    return [
      `<label class="sfx-f"><span>乐器</span><select class="mini-select sfx-inst">${instOpts}</select></label>`,
      field("sfx-base-hz", "基频Hz", num(ly.base_hz, 587.33), 10, 60, 6000),
      field("sfx-bright", "明亮度", num(ly.brightness, 0.78), 0.05, 0.1, 1.0),
    ].join("");
  }
  return [
    field("sfx-base-hz", "基频Hz", num(ly.base_hz, t === "impact" ? 160 : 440), 10, 36, 8000),
    t !== "impact" ? field("sfx-bright", "明亮度", num(ly.brightness, 0.78), 0.05, 0.1, 1.0) : "",
    ["dizi", "xiao", "guqin", "pad"].includes(t)
      ? field("sfx-vibrato", "颤音", num(ly.vibrato, 0.35), 0.05, 0, 1.0)
      : "",
  ].join("");
}

function renderLayerCard(ly, idx, totalDur) {
  const t = String(ly.type || "sweep").toLowerCase();
  const meta = TYPE_META[t] || { label: t, color: "#94a3b8" };
  const typeOpts = SFX_LAYER_TYPES.map(
    (opt) => `<option value="${opt.id}" ${opt.id === t ? "selected" : ""}>${escapeHtml(opt.label)}</option>`
  ).join("");
  const delay = num(ly.delay, 0);
  const dur = num(ly.duration, Math.max(0.08, totalDur - delay));
  const gain = num(ly.gain, 0.7);
  const pan = num(ly.pan, 0);
  const flt = ly.filter || ly.biquad || null;
  const fltType = flt ? String(flt.type || flt.mode || "lp").toLowerCase() : "none";
  const fltOpts = [
    ["none", "无滤波"],
    ["lp", "低通 LP"],
    ["hp", "高通 HP"],
    ["bp", "带通 BP"],
    ["peak", "峰值 EQ"],
  ]
    .map(([v, l]) => `<option value="${v}" ${fltType === v ? "selected" : ""}>${l}</option>`)
    .join("");
  const adsr = ly.adsr || null;

  return `<div class="aud-track-card sfx-layer-card" data-sfx-idx="${idx}" style="border-left:3px solid ${meta.color};">
    <div class="aud-track-head" style="flex-wrap:wrap;gap:6px;">
      <strong style="font-size:11px;color:${meta.color};">#${idx + 1}</strong>
      <select class="mini-select sfx-type">${typeOpts}</select>
      <label class="sfx-f"><span>延迟</span><input type="range" class="sfx-delay" min="0" max="${Math.max(1.5, totalDur)}" step="0.005" value="${delay.toFixed(3)}" style="width:68px;"><em class="sfx-delay-val">${delay.toFixed(2)}s</em></label>
      <label class="sfx-f"><span>时长</span><input type="range" class="sfx-dur" min="0.03" max="${Math.max(2.0, totalDur)}" step="0.01" value="${dur.toFixed(2)}" style="width:68px;"><em class="sfx-dur-val">${dur.toFixed(2)}s</em></label>
      <label class="sfx-f"><span>增益</span><input type="range" class="sfx-gain" min="0" max="1.6" step="0.02" value="${gain.toFixed(2)}" style="width:62px;"><em class="sfx-gain-val">${gain.toFixed(2)}</em></label>
      <label class="sfx-f"><span>声像</span><input type="range" class="sfx-pan" min="-1" max="1" step="0.05" value="${pan.toFixed(2)}" style="width:52px;"></label>
      <button type="button" class="btn small secondary sfx-btn-del" data-sfx-del="${idx}" title="删除该音层" style="margin-left:auto;padding:2px 6px;">✕</button>
    </div>
    <div class="sfx-param-row">${renderLayerTypeFields(ly)}</div>
    <div class="sfx-dsp-row">
      <label class="sfx-f"><span>Biquad滤波</span><select class="mini-select sfx-flt-type">${fltOpts}</select></label>
      <label class="sfx-f"><span>起Hz</span><input type="number" class="sfx-flt-s" value="${num(flt?.start_hz ?? flt?.cutoff_hz, 1800)}" step="50" min="30" max="16000"></label>
      <label class="sfx-f"><span>止Hz</span><input type="number" class="sfx-flt-e" value="${num(flt?.end_hz ?? flt?.cutoff_end_hz ?? flt?.start_hz ?? flt?.cutoff_hz, 1800)}" step="50" min="30" max="16000"></label>
      <label class="sfx-f"><span>Q</span><input type="number" class="sfx-flt-q" value="${num(flt?.q, 1.0)}" step="0.1" min="0.3" max="12"></label>
      <label class="ed-chk" style="font-size:11px;margin-left:6px;"><input type="checkbox" class="sfx-adsr-on" ${adsr ? "checked" : ""}> ADSR</label>
      <label class="sfx-f"><span>A</span><input type="number" class="sfx-adsr-a" value="${num(adsr?.attack, 0.005)}" step="0.005" min="0.001" max="2"></label>
      <label class="sfx-f"><span>D</span><input type="number" class="sfx-adsr-d" value="${num(adsr?.decay, 0.08)}" step="0.01" min="0.005" max="2"></label>
      <label class="sfx-f"><span>S</span><input type="number" class="sfx-adsr-s" value="${num(adsr?.sustain, 0.55)}" step="0.05" min="0" max="1"></label>
      <label class="sfx-f"><span>R</span><input type="number" class="sfx-adsr-r" value="${num(adsr?.release, 0.12)}" step="0.01" min="0.005" max="2"></label>
    </div>
  </div>`;
}

export function renderSfxLayeredMixer(box, audio) {
  const totalDur = Math.max(0.15, num(audio.duration, 0.6));
  const layers = audio.layers || [];
  const addOpts = SFX_LAYER_TYPES.map((t) => `<option value="${t.id}">${escapeHtml(t.label)}</option>`).join("");
  const laneHtml = layers
    .map((ly, i) => {
      const meta = TYPE_META[String(ly.type || "").toLowerCase()] || { color: "#94a3b8" };
      const d0 = Math.max(0, num(ly.delay, 0));
      const dl = Math.max(0.03, num(ly.duration, totalDur - d0));
      const leftPct = Math.min(95, (d0 / totalDur) * 100);
      const widthPct = Math.max(4, Math.min(100 - leftPct, (dl / totalDur) * 100));
      return `<div class="sfx-tl-bar" data-sfx-drag="${i}" style="left:${leftPct.toFixed(1)}%;width:${widthPct.toFixed(1)}%;background:${meta.color};" title="拖拽调节 #${i + 1} ${ly.type} 延时 (${d0.toFixed(2)}s)">#${i + 1} ${escapeHtml(ly.type)}</div>`;
    })
    .join("");

  box.innerHTML = `
    <div style="display:flex;gap:10px;flex-wrap:wrap;align-items:center;">
      <label style="font-size:12px;">总时长 <input type="range" id="audSfxDur" min="0.1" max="3.0" step="0.05" value="${totalDur}" style="width:84px;"> <strong id="audSfxDurVal">${totalDur.toFixed(2)}s</strong></label>
      <label style="font-size:12px;">混响 <input type="range" id="audMixRev" min="0" max="0.65" step="0.02" value="${num(audio.reverb, 0.16)}" style="width:72px;"> <span id="audMixRevVal">${num(audio.reverb, 0.16).toFixed(2)}</span></label>
      <label style="font-size:12px;">声场宽 <input type="range" id="audSfxWidth" min="0" max="1.0" step="0.02" value="${num(audio.stereo_width, 0.26)}" style="width:72px;"> <span id="audSfxWidthVal">${num(audio.stereo_width, 0.26).toFixed(2)}</span></label>
      <label style="font-size:12px;">种子 <input type="number" id="audSfxSeed" value="${num(audio.seed, 42)}" style="width:60px;" class="mini-select"></label>
      <select id="audSfxNewType" class="mini-select">${addOpts}</select>
      <button type="button" class="btn small secondary" id="audSfxAddLayer">+ 新增音层</button>
      <button type="button" class="btn small primary" id="audBtnApplyMix">▶ 应用音层并试听</button>
    </div>
    <div class="sfx-tl-lane" id="audSfxTimelineLane">${laneHtml || '<span class="muted" style="font-size:11px;">暂无音层，点击「+ 新增音层」添加</span>'}</div>
    <div id="audSfxLayerList" style="display:flex;flex-direction:column;gap:6px;margin-top:6px;">
      ${layers.map((ly, i) => renderLayerCard(ly, i, totalDur)).join("")}
    </div>
  `;
}

export function collectSfxLayersFromDom() {
  const cards = document.querySelectorAll("#audMixerBox .sfx-layer-card");
  return Array.from(cards).map((card) => {
    const type = card.querySelector(".sfx-type")?.value || "sweep";
    const ly = {
      type,
      delay: r3(card.querySelector(".sfx-delay")?.value),
      duration: r3(card.querySelector(".sfx-dur")?.value),
      gain: r3(card.querySelector(".sfx-gain")?.value),
      pan: r3(card.querySelector(".sfx-pan")?.value),
    };
    const qVal = (sel) => card.querySelector(sel)?.value;
    if (type === "sub_boom") {
      ly.start_hz = r3(qVal(".sfx-start-hz"));
      ly.end_hz = r3(qVal(".sfx-end-hz"));
      ly.drop_sec = r3(qVal(".sfx-drop-sec"));
      ly.drive = r3(qVal(".sfx-drive"));
      ly.punch_click = r3(qVal(".sfx-punch"));
    } else if (type === "transient_crack") {
      ly.snap_ms = r3(qVal(".sfx-snap-ms"));
      ly.center_hz = r3(qVal(".sfx-center-hz"));
      ly.q = r3(qVal(".sfx-q"));
      ly.ring_mod = r3(qVal(".sfx-ring-mod"));
      ly.carrier_hz = r3(qVal(".sfx-carrier-hz"));
      ly.mod_hz = r3(qVal(".sfx-mod-hz"));
    } else if (type === "wind_whoosh" || type === "noise_burst") {
      ly.cutoff_hz = r3(qVal(".sfx-cutoff-hz"));
    } else if (type === "sweep") {
      ly.start_hz = r3(qVal(".sfx-start-hz"));
      ly.end_hz = r3(qVal(".sfx-end-hz"));
      ly.waveform = qVal(".sfx-waveform") || "sine";
    } else if (type === "chime_arp") {
      ly.root_midi = Math.round(num(qVal(".sfx-root-midi"), 74));
      ly.notes = Math.round(num(qVal(".sfx-notes"), 5));
      ly.scale = qVal(".sfx-scale") || "pentatonic_gong";
      if (card.querySelector(".sfx-desc")?.checked) ly.descending = true;
    } else if (type === "pluck") {
      ly.instrument = qVal(".sfx-inst") || "guzheng";
      ly.base_hz = r3(qVal(".sfx-base-hz"));
      ly.brightness = r3(qVal(".sfx-bright"));
    } else {
      ly.base_hz = r3(qVal(".sfx-base-hz"));
      if (card.querySelector(".sfx-bright")) ly.brightness = r3(qVal(".sfx-bright"));
      if (card.querySelector(".sfx-vibrato")) ly.vibrato = r3(qVal(".sfx-vibrato"));
    }
    const fltType = qVal(".sfx-flt-type");
    if (fltType && fltType !== "none") {
      ly.filter = {
        type: fltType,
        start_hz: r3(qVal(".sfx-flt-s")),
        end_hz: r3(qVal(".sfx-flt-e")),
        q: r3(qVal(".sfx-flt-q")),
      };
    }
    if (card.querySelector(".sfx-adsr-on")?.checked) {
      ly.adsr = {
        attack: r3(qVal(".sfx-adsr-a")),
        decay: r3(qVal(".sfx-adsr-d")),
        sustain: r3(qVal(".sfx-adsr-s")),
        release: r3(qVal(".sfx-adsr-r")),
      };
    }
    return ly;
  });
}

function serializeSfxLayersYaml(layers) {
  const lines = ["  layers:"];
  for (const ly of layers) {
    lines.push(`    - type: ${ly.type}`);
    for (const [k, v] of Object.entries(ly)) {
      if (k !== "type" && k !== "filter" && k !== "adsr" && v !== undefined) lines.push(`      ${k}: ${v}`);
    }
    if (ly.filter) {
      lines.push("      filter:", ...Object.entries(ly.filter).map(([k, v]) => `        ${k}: ${v}`));
    }
    if (ly.adsr) {
      lines.push("      adsr:", ...Object.entries(ly.adsr).map(([k, v]) => `        ${k}: ${v}`));
    }
  }
  return lines.join("\n") + "\n";
}

export function syncSfxMixerToYaml(yaml) {
  let out = yaml;
  const setScalar = (key, val) => {
    const re = new RegExp(`^(\\s*${key}:\\s*).*$`, "m");
    out = re.test(out) ? out.replace(re, `$1${val}`) : out.replace(/^(\s*layers:\s*)$/m, `  ${key}: ${val}\n$1`);
  };
  if ($("audSfxDur")) setScalar("duration", $("audSfxDur").value);
  if ($("audMixRev")) setScalar("reverb", $("audMixRev").value);
  if ($("audSfxWidth")) setScalar("stereo_width", $("audSfxWidth").value);
  if ($("audSfxSeed")) setScalar("seed", $("audSfxSeed").value);
  const layers = collectSfxLayersFromDom();
  if (state.audioBlueprint?.audio) state.audioBlueprint.audio.layers = layers;
  const layerBlock = serializeSfxLayersYaml(layers);
  const idx = out.search(/^\s*layers:\s*$/m);
  return idx >= 0 ? out.slice(0, idx) + layerBlock : out.trimEnd() + "\n" + layerBlock;
}

export function bindSfxMixerInteractions(onApply) {
  const box = $("audMixerBox");
  if (!box) return;
  let dragIdx = -1;
  let dragStartX = 0;
  let dragOrigDelay = 0;

  box.addEventListener("pointerdown", (e) => {
    const bar = e.target.closest("[data-sfx-drag]");
    if (!bar) return;
    dragIdx = Number(bar.dataset.sfxDrag);
    dragStartX = e.clientX;
    const card = box.querySelector(`.sfx-layer-card[data-sfx-idx="${dragIdx}"]`);
    dragOrigDelay = num(card?.querySelector(".sfx-delay")?.value, 0);
    bar.setPointerCapture?.(e.pointerId);
  });

  box.addEventListener("pointermove", (e) => {
    if (dragIdx < 0) return;
    const lane = $("audSfxTimelineLane");
    if (!lane) return;
    const totalDur = Math.max(0.15, num($("audSfxDur")?.value, 0.6));
    const dx = e.clientX - dragStartX;
    const newDelay = Math.max(0, Math.min(totalDur * 0.9, dragOrigDelay + (dx / Math.max(120, lane.clientWidth)) * totalDur));
    const card = box.querySelector(`.sfx-layer-card[data-sfx-idx="${dragIdx}"]`);
    if (card) {
      const inp = card.querySelector(".sfx-delay");
      const val = card.querySelector(".sfx-delay-val");
      if (inp) inp.value = newDelay.toFixed(3);
      if (val) val.textContent = `${newDelay.toFixed(2)}s`;
    }
    const bar = lane.querySelector(`[data-sfx-drag="${dragIdx}"]`);
    if (bar) bar.style.left = `${Math.min(95, (newDelay / totalDur) * 100).toFixed(1)}%`;
  });

  box.addEventListener("pointerup", () => {
    if (dragIdx >= 0) {
      dragIdx = -1;
      $("audYamlEditor").value = syncSfxMixerToYaml($("audYamlEditor").value);
    }
  });

  box.addEventListener("input", (e) => {
    if (e.target.id === "audSfxWidth") $("audSfxWidthVal").textContent = Number(e.target.value).toFixed(2);
    const card = e.target.closest(".sfx-layer-card");
    if (!card) return;
    if (e.target.classList.contains("sfx-delay")) card.querySelector(".sfx-delay-val").textContent = `${Number(e.target.value).toFixed(2)}s`;
    else if (e.target.classList.contains("sfx-dur")) card.querySelector(".sfx-dur-val").textContent = `${Number(e.target.value).toFixed(2)}s`;
    else if (e.target.classList.contains("sfx-gain")) card.querySelector(".sfx-gain-val").textContent = Number(e.target.value).toFixed(2);
  });

  box.addEventListener("change", (e) => {
    if (!e.target.classList.contains("sfx-type") || !state.audioBlueprint?.audio) return;
    const card = e.target.closest(".sfx-layer-card");
    const idx = Number(card?.dataset.sfxIdx);
    const layers = collectSfxLayersFromDom();
    if (idx >= 0 && idx < layers.length) {
      const cur = layers[idx];
      layers[idx] = { ...createDefaultSfxLayer(e.target.value), delay: cur.delay, gain: cur.gain, pan: cur.pan };
      state.audioBlueprint.audio.layers = layers;
      renderSfxLayeredMixer(box, state.audioBlueprint.audio);
      $("audYamlEditor").value = syncSfxMixerToYaml($("audYamlEditor").value);
    }
  });

  box.addEventListener("click", (e) => {
    if (e.target.id === "audSfxAddLayer" && state.audioBlueprint?.audio) {
      const layers = collectSfxLayersFromDom();
      const newType = $("audSfxNewType")?.value || "transient_crack";
      layers.push(createDefaultSfxLayer(newType));
      state.audioBlueprint.audio.layers = layers;
      renderSfxLayeredMixer(box, state.audioBlueprint.audio);
      $("audYamlEditor").value = syncSfxMixerToYaml($("audYamlEditor").value);
      onApply?.();
      return;
    }
    const delBtn = e.target.closest("[data-sfx-del]");
    if (delBtn && state.audioBlueprint?.audio) {
      const idx = Number(delBtn.dataset.sfxDel);
      const layers = collectSfxLayersFromDom();
      if (layers.length <= 1) return;
      layers.splice(idx, 1);
      state.audioBlueprint.audio.layers = layers;
      renderSfxLayeredMixer(box, state.audioBlueprint.audio);
      $("audYamlEditor").value = syncSfxMixerToYaml($("audYamlEditor").value);
      onApply?.();
    }
  });
}
