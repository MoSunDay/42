/**
 * Audio Studio UI renderers: metrics strip, seed variants bar, 12-instrument
 * audition bar, visual BGM/SFX mixer controls, and mixer-to-YAML sync.
 */

import { INST_LABELS, state, $ } from "../state.js";
import { renderSfxLayeredMixer, syncSfxMixerToYaml } from "./sfx_mixer.js";

export function renderInstrumentAuditionChips() {
  const box = $("audInstChips");
  if (!box || box.childElementCount > 0) return;
  const freqs = {
    guzheng: 587.33,
    pipa: 659.25,
    guqin: 293.66,
    dizi: 880,
    xiao: 523.25,
    bianzhong: 587.33,
    bell: 1174.66,
    tanggu: 140,
    muyu: 540,
    gong: 196,
    pad: 293.66,
    wind: 260,
  };
  box.innerHTML = Object.entries(INST_LABELS)
    .map(
      ([k, lbl]) =>
        `<button class="chip" data-aud-inst="${k}" data-hz="${freqs[k] || 440}">${lbl} (${k})</button>`
    )
    .join("");
}

export function updateAudioMetrics(kind, m) {
  $("audPillKind").textContent = (kind || "bgm").toUpperCase();
  $("audPillDur").textContent = `时长 ${m.duration_sec != null ? Number(m.duration_sec).toFixed(2) : "--"}s`;
  $("audPillPeak").textContent = `Peak ${m.peak_db != null ? Number(m.peak_db).toFixed(2) : "--"} dBFS`;
  $("audPillRms").textContent = `RMS ${m.rms_db != null ? Number(m.rms_db).toFixed(2) : "--"} dBFS`;
  $("audPillSeam").textContent = `Loop接缝 ${m.loop_seam_diff != null ? Number(m.loop_seam_diff).toFixed(4) : "0.0000"}`;
}

export function renderAudioVariants(id, meta) {
  const bar = $("audVariantsBar");
  const vars = meta?.variants || [];
  if (!vars.length) {
    bar.innerHTML = "";
    return;
  }
  const btns = [`<button class="chip" data-var-url="/dist/audio/${id}/${id}.wav">▶ 主变体</button>`];
  vars.forEach((v, idx) => {
    btns.push(`<button class="chip" data-var-url="/dist/audio/${id}/${v}">▶ 随机变体 #${idx + 1}</button>`);
  });
  bar.innerHTML =
    `<span class="muted" style="font-size:12px;align-self:center;">种子变体试听:</span>` +
    btns.join("");
}

export function renderAudioMixer(bp) {
  const box = $("audMixerBox");
  const audio = bp?.audio;
  if (!audio) {
    box.innerHTML = "";
    return;
  }
  if (audio.kind === "bgm") {
    const scales = [
      "pentatonic_gong",
      "pentatonic_shang",
      "pentatonic_jue",
      "pentatonic_zhi",
      "pentatonic_yu",
      "major",
      "minor",
    ];
    const scaleOpts = scales
      .map((s) => `<option value="${s}" ${audio.scale === s ? "selected" : ""}>${s}</option>`)
      .join("");
    const tracks = audio.tracks || [];
    const trackHtml = tracks
      .map((tr, idx) => {
        const instOpts = Object.entries(INST_LABELS)
          .map(
            ([k, lbl]) =>
              `<option value="${k}" ${tr.instrument === k ? "selected" : ""}>${lbl} (${k})</option>`
          )
          .join("");
        return `<div class="aud-track-card" data-track-idx="${idx}">
          <div class="aud-track-head">
            <strong style="font-size:12px;min-width:90px;">${tr.name || "音轨 " + (idx + 1)}</strong>
            <select class="mini-select aud-tr-inst">${instOpts}</select>
            <label class="muted" style="font-size:11px;">音量 <input type="range" class="aud-tr-vol" min="0" max="1.2" step="0.02" value="${tr.volume ?? 0.7}" style="width:74px;"></label>
            <label class="muted" style="font-size:11px;">声像 <input type="range" class="aud-tr-pan" min="-1" max="1" step="0.05" value="${tr.pan ?? 0}" style="width:64px;"></label>
            <label class="ed-chk" style="font-size:11px;"><input type="checkbox" class="aud-tr-mute" ${tr.muted ? "checked" : ""}> 静音</label>
          </div>
          <input type="text" class="aud-track-pat" value="${String(tr.pattern || "").replace(/"/g, "&quot;")}" placeholder="简谱小节如: 1 2 3 5 | 6 5 3 2 (留空则风声连续)">
        </div>`;
      })
      .join("");
    box.innerHTML = `
      <div style="display:flex;gap:12px;flex-wrap:wrap;align-items:center;">
        <label style="font-size:12px;">BPM <input type="range" id="audMixBpm" min="50" max="175" step="1" value="${audio.bpm || 92}" style="width:100px;"> <strong id="audMixBpmVal">${audio.bpm || 92}</strong></label>
        <label style="font-size:12px;">音阶 <select id="audMixScale" class="mini-select">${scaleOpts}</select></label>
        <label style="font-size:12px;">根音MIDI <input type="number" id="audMixRoot" value="${audio.root_midi || 62}" min="40" max="76" style="width:54px;" class="mini-select"></label>
        <label style="font-size:12px;">混响 <input type="range" id="audMixRev" min="0" max="0.75" step="0.02" value="${audio.reverb ?? 0.3}" style="width:80px;"> <span id="audMixRevVal">${Number(audio.reverb ?? 0.3).toFixed(2)}</span></label>
        <button class="btn small primary" id="audBtnApplyMix">应用参数并试听</button>
      </div>
      <div style="display:flex;flex-direction:column;gap:6px;margin-top:4px;">${trackHtml}</div>
    `;
  } else {
    renderSfxLayeredMixer(box, audio);
  }
}

export function syncMixerToYaml() {
  let yaml = $("audYamlEditor").value;
  if (state.audioBlueprint?.audio?.kind === "sfx") {
    $("audYamlEditor").value = syncSfxMixerToYaml(yaml);
    return;
  }
  if ($("audMixBpm")) yaml = yaml.replace(/^(\s*bpm:\s*).*$/m, `$1${$("audMixBpm").value}`);
  if ($("audMixScale")) yaml = yaml.replace(/^(\s*scale:\s*).*$/m, `$1${$("audMixScale").value}`);
  if ($("audMixRoot")) yaml = yaml.replace(/^(\s*root_midi:\s*).*$/m, `$1${$("audMixRoot").value}`);
  if ($("audMixRev")) yaml = yaml.replace(/^(\s*reverb:\s*).*$/m, `$1${$("audMixRev").value}`);
  if ($("audSfxDur")) yaml = yaml.replace(/^(\s*duration:\s*).*$/m, `$1${$("audSfxDur").value}`);
  if ($("audSfxSeed")) yaml = yaml.replace(/^(\s*seed:\s*).*$/m, `$1${$("audSfxSeed").value}`);

  const trackCards = document.querySelectorAll("#audMixerBox .aud-track-card");
  if (trackCards.length && state.audioBlueprint?.audio?.tracks) {
    const lines = ["  tracks:"];
    trackCards.forEach((card, idx) => {
      const orig = state.audioBlueprint.audio.tracks[idx] || {};
      const inst = card.querySelector(".aud-tr-inst").value;
      const vol = card.querySelector(".aud-tr-vol").value;
      const pan = card.querySelector(".aud-tr-pan").value;
      const muted = card.querySelector(".aud-tr-mute").checked;
      const pat = card.querySelector(".aud-track-pat").value;
      lines.push(`    - name: ${orig.name || "Track " + (idx + 1)}`);
      lines.push(`      instrument: ${inst}`);
      lines.push(`      volume: ${vol}`);
      lines.push(`      pan: ${pan}`);
      if (orig.octave != null) lines.push(`      octave: ${orig.octave}`);
      if (orig.brightness != null) lines.push(`      brightness: ${orig.brightness}`);
      if (orig.vibrato != null) lines.push(`      vibrato: ${orig.vibrato}`);
      if (muted) lines.push(`      muted: true`);
      lines.push(`      pattern: "${pat.replace(/"/g, '\\"')}"`);
    });
    const tracksIdx = yaml.search(/^\s*tracks:\s*$/m);
    if (tracksIdx >= 0) {
      yaml = yaml.slice(0, tracksIdx) + lines.join("\n") + "\n";
    }
  }
  $("audYamlEditor").value = yaml;
}
