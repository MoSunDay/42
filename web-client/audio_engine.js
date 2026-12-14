/**
 * 《仙盟斩道》 Zero-Latency Pure-Functional WebAudio Engine (zero JS `class`).
 * 1. Worker OnceLock resident catalog + battle-entry multi-variant AudioBuffer prewarm pool
 * 2. Multi-variant AudioBuffer cache `(audioId, variantIdx)` + `±4%` playbackRate jitter
 * 3. `32ms` anti-swallow dedup (`48ms` combos & `65ms` AOE preserved) + up to `6` SFX/frame
 * 4. `DynamicsCompressorNode` master bus + `-4.5 dB` (`20ms`/`260ms`) BGM sidechain ducking
 */

export const AUDIO_SAMPLE_RATE = 44100;
export const SFX_DEDUP_WINDOW_MS = 32;
export const MAX_SFX_PER_FRAME = 6;
export const MAX_POLYPHONIC_VOICES = 16;
export const SFX_RATE_JITTER = 0.04;
export const BGM_DUCK_DB = -4.5;
export const BGM_DUCK_TARGET_GAIN = Math.pow(10, BGM_DUCK_DB / 20);
export const BGM_DUCK_ATTACK_SEC = 0.020;
export const BGM_DUCK_RELEASE_SEC = 0.260;

export const DUCK_TRIGGER_SFX_IDS = Object.freeze(new Set([
  "sfx_crit_burst",
  "sfx_triple_combo",
  "sfx_artifact_cast",
  "sfx_shield_break",
]));

const RATE_JITTER_OFFSETS = Object.freeze([0.0, 0.024, -0.026, 0.038, -0.018, 0.014, -0.036]);

export const computePlaybackRateJitter = (variantIdx, playSeq) => {
  const idx = Math.abs((playSeq + variantIdx) | 0) % RATE_JITTER_OFFSETS.length;
  const rate = 1.0 + RATE_JITTER_OFFSETS[idx];
  return Math.max(1.0 - SFX_RATE_JITTER, Math.min(1.0 + SFX_RATE_JITTER, rate));
};

export const selectNextVariant = (audioId, totalVariants, cursorMap) => {
  const count = Math.max(1, Math.min(8, Number(totalVariants) || 1));
  const prev = cursorMap.get(audioId) || 0;
  cursorMap.set(audioId, prev + 1);
  return prev % count;
};

export const decodeInterleavedStereoPcm = (ctx, pcm, sampleRate = AUDIO_SAMPLE_RATE) => {
  if (!ctx || !pcm || pcm.length < 2) return null;
  const frames = Math.floor(pcm.length / 2);
  if (frames <= 0) return null;
  const abuf = ctx.createBuffer(2, frames, sampleRate);
  const left = abuf.getChannelData(0);
  const right = abuf.getChannelData(1);
  for (let i = 0; i < frames; i += 1) {
    left[i] = pcm[i * 2];
    right[i] = pcm[i * 2 + 1];
  }
  return abuf;
};

export const normalizeSfxCue = (raw) => {
  if (typeof raw === "string") {
    const duck = DUCK_TRIGGER_SFX_IDS.has(raw);
    return { audioId: raw, duckBgm: duck, duckDb: duck ? BGM_DUCK_DB : 0, gain: 1.0 };
  }
  if (!raw || typeof raw !== "object") return null;
  const audioId = raw.audio_id || raw.audioId || "";
  if (!audioId) return null;
  const duckBgm = Boolean(raw.duck_bgm || raw.duckBgm || DUCK_TRIGGER_SFX_IDS.has(audioId));
  const rawDb = Number(raw.duck_db ?? raw.duckDb);
  const duckDb = duckBgm ? (Number.isFinite(rawDb) && rawDb < -0.1 ? rawDb : BGM_DUCK_DB) : 0;
  const rawGain = Number(raw.gain);
  const gain = Number.isFinite(rawGain) ? Math.max(0.1, Math.min(2.0, rawGain)) : 1.0;
  return { audioId, duckBgm, duckDb, gain };
};

export const createWebAudioEngine = ({
  workerUrl = "./audio_worker.js",
  audioContextFactory = null,
  workerFactory = null,
} = {}) => {
  let ctx = null;
  let masterGain = null;
  let masterCompressor = null;
  let sfxGain = null;
  let bgmBaseGain = null;
  let bgmDuckGain = null;
  let unlocked = false;
  let worker = null;
  let reqSeq = 1;
  let playSeq = 0;
  let activeVoices = 0;
  let activeBgmId = "";
  let activeBgmSource = null;
  let activeBgmDeckGain = null;
  let desiredBgmId = "";
  let bgmVolumeMul = 0.8;
  let sfxVolumeMul = 0.9;

  const bufferCache = new Map();
  const variantCounts = new Map();
  const variantCursors = new Map();
  const lastPlayedMs = new Map();
  const inflightKeys = new Set();
  const pendingCallbacks = new Map();
  const stats = {
    prewarmCompleted: 0,
    playedCount: 0,
    dedupSkipped: 0,
    duckCount: 0,
    catalogLoads: 0,
    lastSynthMs: 0,
    lastTriggerLatencyMs: 0,
    maxTriggerLatencyMs: 0,
  };

  const cacheKey = (audioId, variantIdx) => `${audioId}#${variantIdx}`;
  const getVariantsFor = (id) => (variantCounts.has(id) ? variantCounts.get(id) : (id.startsWith("bgm_") ? 1 : 3));

  const ensureContextGraph = () => {
    if (ctx) return ctx;
    const makeCtx = audioContextFactory || (() => {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      return AudioCtx ? new AudioCtx({ latencyHint: "interactive" }) : null;
    });
    ctx = makeCtx();
    if (!ctx) return null;

    masterGain = ctx.createGain();
    masterGain.gain.value = 0.88;
    masterGain.connect(ctx.destination);

    if (typeof ctx.createDynamicsCompressor === "function") {
      masterCompressor = ctx.createDynamicsCompressor();
      masterCompressor.threshold.value = -8.0;
      masterCompressor.knee.value = 12.0;
      masterCompressor.ratio.value = 6.0;
      masterCompressor.attack.value = 0.003;
      masterCompressor.release.value = 0.12;
      masterCompressor.connect(masterGain);
    } else {
      masterCompressor = masterGain;
    }

    sfxGain = ctx.createGain();
    sfxGain.gain.value = 0.92 * sfxVolumeMul;
    sfxGain.connect(masterCompressor);

    bgmDuckGain = ctx.createGain();
    bgmDuckGain.gain.value = 1.0;
    bgmDuckGain.connect(masterCompressor);

    bgmBaseGain = ctx.createGain();
    bgmBaseGain.gain.value = 0.72 * bgmVolumeMul;
    bgmBaseGain.connect(bgmDuckGain);
    return ctx;
  };

  const handleWorkerMessage = (ev) => {
    const { ok, id, audioId, variantIdx = 0, pcm, isPrewarm, synthMs, catalogLoads } = ev.data || {};
    const key = audioId ? cacheKey(audioId, variantIdx) : "";
    if (key) inflightKeys.delete(key);
    if (typeof catalogLoads === "number" && catalogLoads > 0) stats.catalogLoads = catalogLoads;
    if (typeof synthMs === "number") stats.lastSynthMs = synthMs;

    let decoded = null;
    if (ok && pcm && ensureContextGraph()) {
      decoded = decodeInterleavedStereoPcm(ctx, pcm, AUDIO_SAMPLE_RATE);
      if (decoded && key) {
        bufferCache.set(key, decoded);
        if (isPrewarm) stats.prewarmCompleted += 1;
      }
    }
    if (id && pendingCallbacks.has(id)) {
      const cb = pendingCallbacks.get(id);
      pendingCallbacks.delete(id);
      cb(decoded);
    }
  };

  const ensureWorker = () => {
    if (worker) return worker;
    try {
      worker = workerFactory
        ? workerFactory(workerUrl)
        : (typeof Worker !== "undefined" ? new Worker(workerUrl, { type: "module" }) : null);
      if (worker) worker.onmessage = handleWorkerMessage;
    } catch (_) {}
    return worker;
  };

  const requestVariantSynth = (audioId, variantIdx, loopBgm, onDecoded) => {
    const key = cacheKey(audioId, variantIdx);
    const existing = bufferCache.get(key);
    if (existing) {
      if (onDecoded) onDecoded(existing);
      return;
    }
    const w = ensureWorker();
    if (!w || (inflightKeys.has(key) && !onDecoded)) return;
    inflightKeys.add(key);
    const id = onDecoded ? reqSeq++ : 0;
    if (id) pendingCallbacks.set(id, onDecoded);
    w.postMessage({ id, cmd: "synth", audioId, variantIdx, variantSeed: variantIdx, loopBgm: Boolean(loopBgm) });
  };

  const triggerBgmDuck = (duckDb = BGM_DUCK_DB) => {
    if (!ctx || !bgmDuckGain) return;
    const now = ctx.currentTime;
    const clampedDb = Math.max(-12.0, Math.min(-0.5, Number(duckDb) || BGM_DUCK_DB));
    const targetLinear = Math.pow(10, clampedDb / 20);
    const param = bgmDuckGain.gain;
    const currentVal = Math.max(0.05, param.value || 1.0);
    param.cancelScheduledValues?.(now);
    param.setValueAtTime?.(currentVal, now);
    param.linearRampToValueAtTime?.(targetLinear, now + BGM_DUCK_ATTACK_SEC);
    if (typeof param.exponentialRampToValueAtTime === "function") {
      param.exponentialRampToValueAtTime(1.0, now + BGM_DUCK_ATTACK_SEC + BGM_DUCK_RELEASE_SEC);
    } else {
      param.linearRampToValueAtTime?.(1.0, now + BGM_DUCK_ATTACK_SEC + BGM_DUCK_RELEASE_SEC);
    }
    stats.duckCount += 1;
  };

  const startDecodedSfxBuffer = (abuf, cue, variantIdx, startedAtMs) => {
    if (!ctx || !sfxGain || !abuf || activeVoices >= MAX_POLYPHONIC_VOICES) return false;
    const src = ctx.createBufferSource();
    src.buffer = abuf;
    src.loop = false;
    if (src.playbackRate) src.playbackRate.value = computePlaybackRateJitter(variantIdx, playSeq++);

    const voiceGain = ctx.createGain();
    const polyAtten = activeVoices > 3 ? 1.0 / (1.0 + 0.14 * (activeVoices - 3)) : 1.0;
    voiceGain.gain.value = cue.gain * polyAtten;
    src.connect(voiceGain);
    voiceGain.connect(sfxGain);

    activeVoices += 1;
    src.onended = () => { activeVoices = Math.max(0, activeVoices - 1); };
    src.start(0);

    if (cue.duckBgm) triggerBgmDuck(cue.duckDb);
    const latency = Math.max(0, performance.now() - startedAtMs);
    stats.lastTriggerLatencyMs = latency;
    if (latency > stats.maxTriggerLatencyMs) stats.maxTriggerLatencyMs = latency;
    stats.playedCount += 1;
    return true;
  };

  const findAnyCachedVariant = (audioId, totalVariants) => {
    for (let v = 0; v < totalVariants; v += 1) {
      const hit = bufferCache.get(cacheKey(audioId, v));
      if (hit) return { buffer: hit, variantIdx: v };
    }
    return null;
  };

  const playSfx = (cueOrId, nowMs = performance.now()) => {
    if (!unlocked) return false;
    const cue = normalizeSfxCue(cueOrId);
    if (!cue) return false;

    const prevMs = lastPlayedMs.get(cue.audioId);
    if (prevMs !== undefined && nowMs >= prevMs && (nowMs - prevMs) < SFX_DEDUP_WINDOW_MS) {
      stats.dedupSkipped += 1;
      return false;
    }
    lastPlayedMs.set(cue.audioId, nowMs);

    const totalVariants = getVariantsFor(cue.audioId);
    const variantIdx = selectNextVariant(cue.audioId, totalVariants, variantCursors);
    const exactBuf = bufferCache.get(cacheKey(cue.audioId, variantIdx));
    if (exactBuf) return startDecodedSfxBuffer(exactBuf, cue, variantIdx, nowMs);

    const fallback = findAnyCachedVariant(cue.audioId, totalVariants);
    if (fallback) {
      requestVariantSynth(cue.audioId, variantIdx, false, null);
      return startDecodedSfxBuffer(fallback.buffer, cue, fallback.variantIdx, nowMs);
    }

    requestVariantSynth(cue.audioId, variantIdx, false, (decoded) => {
      if (decoded) startDecodedSfxBuffer(decoded, cue, variantIdx, nowMs);
    });
    return true;
  };

  const playSfxBatch = (cues, nowMs = performance.now()) => {
    if (!unlocked || !Array.isArray(cues) || cues.length === 0) return 0;
    let triggered = 0;
    const limit = Math.min(cues.length, MAX_SFX_PER_FRAME);
    for (let i = 0; i < limit; i += 1) {
      if (playSfx(cues[i], nowMs)) triggered += 1;
    }
    return triggered;
  };

  const startBgmBuffer = (bgmId, abuf) => {
    if (!ctx || !bgmBaseGain || !abuf || desiredBgmId !== bgmId) return;
    if (activeBgmId === bgmId && activeBgmSource) return;
    const now = ctx.currentTime;
    if (activeBgmSource && activeBgmDeckGain) {
      try {
        activeBgmDeckGain.gain.setValueAtTime(activeBgmDeckGain.gain.value || 1.0, now);
        activeBgmDeckGain.gain.linearRampToValueAtTime(0.0001, now + 0.35);
        activeBgmSource.stop(now + 0.38);
      } catch (_) {}
    }
    const deckGain = ctx.createGain();
    deckGain.gain.setValueAtTime(0.001, now);
    deckGain.gain.linearRampToValueAtTime(1.0, now + 0.35);
    deckGain.connect(bgmBaseGain);

    const src = ctx.createBufferSource();
    src.buffer = abuf;
    src.loop = true;
    src.connect(deckGain);
    src.start(0);
    activeBgmId = bgmId;
    activeBgmSource = src;
    activeBgmDeckGain = deckGain;
  };

  const setBgm = (bgmId) => {
    if (!bgmId || bgmId === desiredBgmId) return;
    desiredBgmId = bgmId;
    if (!unlocked) return;
    const cached = bufferCache.get(cacheKey(bgmId, 0));
    if (cached) { startBgmBuffer(bgmId, cached); return; }
    requestVariantSynth(bgmId, 0, true, (decoded) => { if (decoded) startBgmBuffer(bgmId, decoded); });
  };

  const prewarmManifest = (entries) => {
    if (!Array.isArray(entries) || entries.length === 0) return 0;
    const pendingItems = [];
    for (const entry of entries) {
      const audioId = entry.audio_id || entry.audioId;
      if (!audioId) continue;
      const variants = Math.max(1, Math.min(8, Number(entry.variants) || getVariantsFor(audioId)));
      variantCounts.set(audioId, variants);
      let missing = false;
      for (let v = 0; v < variants; v += 1) {
        if (!bufferCache.has(cacheKey(audioId, v))) { missing = true; break; }
      }
      if (missing) pendingItems.push({ audioId, variants });
    }
    if (pendingItems.length === 0) return 0;
    const w = ensureWorker();
    if (!w) return 0;
    w.postMessage({ cmd: "prewarm", items: pendingItems });
    return pendingItems.length;
  };

  const setVariantManifest = (manifestObj) => {
    if (!manifestObj || typeof manifestObj !== "object") return;
    for (const [id, count] of Object.entries(manifestObj)) {
      variantCounts.set(id, Math.max(1, Math.min(8, Number(count) || 1)));
    }
  };

  const unlock = () => {
    const c = ensureContextGraph();
    try { c?.resume?.(); } catch (_) {}
    unlocked = true;
    ensureWorker();
    if (desiredBgmId && activeBgmId !== desiredBgmId) {
      const target = desiredBgmId;
      desiredBgmId = "";
      setBgm(target);
    }
    return unlocked;
  };

  const clampVol = (v) => (Number.isFinite(Number(v)) ? Math.max(0, Math.min(1, Number(v))) : 1);
  const setVolumes = (bgmMul, sfxMul) => {
    bgmVolumeMul = clampVol(bgmMul);
    sfxVolumeMul = clampVol(sfxMul);
    const now = ctx?.currentTime ?? 0;
    if (bgmBaseGain) {
      try { bgmBaseGain.gain.setTargetAtTime(0.72 * bgmVolumeMul, now, 0.03); }
      catch (_) { bgmBaseGain.gain.value = 0.72 * bgmVolumeMul; }
    }
    if (sfxGain) {
      try { sfxGain.gain.setTargetAtTime(0.92 * sfxVolumeMul, now, 0.02); }
      catch (_) { sfxGain.gain.value = 0.92 * sfxVolumeMul; }
    }
  };

  const getStats = () => Object.freeze({ unlocked, activeBgmId, activeVoices, bgmVolumeMul, sfxVolumeMul, cachedBuffers: bufferCache.size, ...stats });

  return Object.freeze({
    unlock,
    isUnlocked: () => unlocked,
    setVariantManifest,
    prewarmManifest,
    playSfx,
    playSfxBatch,
    setBgm,
    setVolumes,
    triggerBgmDuck,
    getStats,
  });
};
