/**
 * Web Audio API playback engine, live VU meter, waveform canvas renderer,
 * speaker beep self-test, and single-note physical-modeling audition.
 */

import { state, $, toast } from "../state.js";

export function unlockAudioCtx() {
  const AC = window.AudioContext || window.webkitAudioContext;
  if (!AC) return null;
  if (!state.audioCtx) {
    state.audioCtx = new AC();
    state.audioGain = state.audioCtx.createGain();
    state.audioGain.gain.value = Number($("audVolRange")?.value ?? 0.9);
    state.audioAnalyser = state.audioCtx.createAnalyser();
    state.audioAnalyser.fftSize = 256;
    state.audioGain.connect(state.audioAnalyser);
    state.audioAnalyser.connect(state.audioCtx.destination);
  }
  if (state.audioCtx.state === "suspended") {
    state.audioCtx.resume().catch(() => {});
  }
  return state.audioCtx;
}

export function drawAudioWaveform(progress = 0) {
  const canvas = $("audWaveCanvas");
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  ctx.strokeStyle = "rgba(216, 169, 84, 0.22)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(0, h / 2);
  ctx.lineTo(w, h / 2);
  ctx.stroke();

  const wf = state.audioWaveform || [];
  if (!wf.length) return;
  const barW = w / wf.length;
  const playX = progress * w;

  for (let i = 0; i < wf.length; i++) {
    const amp = Math.max(0.03, Math.min(1, wf[i]));
    const bh = amp * (h * 0.86);
    const x = i * barW;
    const y = (h - bh) * 0.5;
    const played = x <= playX;
    ctx.fillStyle = played ? "#eab308" : "rgba(56, 189, 248, 0.62)";
    ctx.fillRect(x + 0.5, y, Math.max(1.5, barW - 1.5), bh);
  }

  if (progress > 0 && progress < 1) {
    ctx.strokeStyle = "#fde68a";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(playX, 0);
    ctx.lineTo(playX, h);
    ctx.stroke();
  }
}

export function stopWebAudio() {
  if (state.audioSource) {
    try {
      state.audioSource.stop();
    } catch (_) {}
    try {
      state.audioSource.disconnect();
    } catch (_) {}
    state.audioSource = null;
  }
  cancelAnimationFrame(state.audioWaveRaf);
  if ($("audVuBar")) $("audVuBar").style.width = "0%";
  if ($("audBtnPlayWeb")) $("audBtnPlayWeb").textContent = "🔊 播放试听";
}

function startVuAndWaveLoop(durationSec, loopFlag) {
  cancelAnimationFrame(state.audioWaveRaf);
  const data = state.audioAnalyser
    ? new Uint8Array(state.audioAnalyser.frequencyBinCount)
    : null;
  const tick = () => {
    if (!state.audioSource || !state.audioCtx) return;
    const elapsed = state.audioCtx.currentTime - state.audioStartTime;
    const pos = loopFlag
      ? elapsed % Math.max(0.01, durationSec)
      : Math.min(elapsed, durationSec);
    drawAudioWaveform(pos / Math.max(0.01, durationSec));
    if (data && state.audioAnalyser && $("audVuBar")) {
      state.audioAnalyser.getByteTimeDomainData(data);
      let peak = 0;
      for (let i = 0; i < data.length; i++) {
        const v = Math.abs(data[i] - 128) / 128;
        if (v > peak) peak = v;
      }
      $("audVuBar").style.width = `${Math.min(100, Math.round(peak * 140))}%`;
    }
    if (!loopFlag && elapsed >= durationSec) {
      stopWebAudio();
      drawAudioWaveform(0);
      return;
    }
    state.audioWaveRaf = requestAnimationFrame(tick);
  };
  tick();
}

export function playDecodedWebAudio(loopFlag = false) {
  const ctx = unlockAudioCtx();
  if (!ctx || !state.audioDecodedBuf) return false;
  const p = $("audPlayer");
  if (p && !p.paused) p.pause();
  stopWebAudio();
  const src = ctx.createBufferSource();
  src.buffer = state.audioDecodedBuf;
  src.loop = Boolean(loopFlag);
  src.connect(state.audioGain);
  src.onended = () => {
    if (state.audioSource === src) stopWebAudio();
  };
  state.audioSource = src;
  state.audioStartTime = ctx.currentTime;
  src.start(0);
  if ($("audBtnPlayWeb")) $("audBtnPlayWeb").textContent = "⏸ 暂停播放";
  startVuAndWaveLoop(state.audioDecodedBuf.duration, Boolean(loopFlag));
  return true;
}

export async function loadAudioUrlIntoPlayer(url, autoPlay = false, loopFlag = false) {
  state.audioCurrentUrl = url;
  const resp = await fetch(url);
  if (!resp.ok) throw new Error(`HTTP ${resp.status} loading ${url}`);
  const ab = await resp.arrayBuffer();
  if (ab.byteLength < 44) throw new Error("WAV 文件内容为空");

  const player = $("audPlayer");
  if (player) {
    if (state.audioBlobUrl) URL.revokeObjectURL(state.audioBlobUrl);
    state.audioBlobUrl = URL.createObjectURL(new Blob([ab], { type: "audio/wav" }));
    player.loop = Boolean(loopFlag);
    player.volume = Number($("audVolRange")?.value ?? 0.9);
    player.src = state.audioBlobUrl;
    player.load();
  }

  const ctx = unlockAudioCtx();
  if (ctx) {
    state.audioDecodedBuf = await ctx.decodeAudioData(ab.slice(0));
    if (autoPlay) playDecodedWebAudio(loopFlag);
  } else if (autoPlay && player) {
    await player.play();
  }
}

export function playBeepTest() {
  const ctx = unlockAudioCtx();
  if (!ctx) return toast("当前浏览器不支持 Web Audio API", true);
  const now = ctx.currentTime;
  [523.25, 659.25, 783.99].forEach((hz, idx) => {
    const osc = ctx.createOscillator();
    const g = ctx.createGain();
    osc.type = "triangle";
    osc.frequency.value = hz;
    g.gain.setValueAtTime(0.001, now + idx * 0.12);
    g.gain.exponentialRampToValueAtTime(0.28, now + idx * 0.12 + 0.02);
    g.gain.exponentialRampToValueAtTime(0.001, now + idx * 0.12 + 0.28);
    osc.connect(g);
    g.connect(state.audioGain);
    osc.start(now + idx * 0.12);
    osc.stop(now + idx * 0.12 + 0.3);
  });
  toast("🔔 已发送五声和弦测试音（若仍听不到声音，请检查系统/浏览器标签页是否静音）");
}

export async function playInstrumentNote(instrument, freqHz, labelText) {
  const ctx = unlockAudioCtx();
  try {
    const resp = await fetch("/api/audio/note", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ instrument, freq_hz: Number(freqHz) || 587.33, duration: 0.85 }),
    });
    if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    const ab = await resp.arrayBuffer();
    if (ctx) {
      const buf = await ctx.decodeAudioData(ab);
      const src = ctx.createBufferSource();
      src.buffer = buf;
      src.connect(state.audioGain);
      src.start(0);
    } else {
      const url = URL.createObjectURL(new Blob([ab], { type: "audio/wav" }));
      const a = new Audio(url);
      await a.play();
      a.onended = () => URL.revokeObjectURL(url);
    }
    $("audStatus").textContent = `🎻 已播放物理建模单音: ${labelText}`;
  } catch (err) {
    toast("试音失败: " + err.message, true);
  }
}
