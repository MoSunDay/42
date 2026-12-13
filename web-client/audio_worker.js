// Dedicated Web Worker running xianforge-core physical-modeling Guofeng audio synthesis
// off the main 60 FPS browser render thread (zero .wav files, zero frame hitches).
// Uses Rust's OnceLock<AssetCatalog> resident cache so 130+ YAML blueprints parse strictly ONCE.

let wasmReady = null;
let wasmMod = null;
const prewarmQueue = [];
const prewarmQueuedKeys = new Set();
let prewarmRunning = false;

const ensureWasm = async () => {
  if (wasmMod) return wasmMod;
  if (!wasmReady) {
    wasmReady = (async () => {
      const mod = await import("./game_client.js");
      if (typeof mod.default === "function") {
        await mod.default();
      }
      wasmMod = mod;
      return mod;
    })();
  }
  return wasmReady;
};

const synthAndPost = async ({
  id = 0,
  cmd = "synth",
  audioId,
  variantIdx = 0,
  variantSeed = 0,
  loopBgm = false,
  isPrewarm = false,
}) => {
  const t0 = performance.now();
  try {
    const mod = await ensureWasm();
    const seed = (variantSeed >>> 0);
    const pcm = mod.wasm_synthesize_audio_pcm(audioId, seed);
    const synthMs = performance.now() - t0;
    const catalogLoads = typeof mod.wasm_audio_catalog_load_count === "function"
      ? mod.wasm_audio_catalog_load_count()
      : 1;
    // Zero-copy ArrayBuffer transfer back to main thread AudioContext
    self.postMessage(
      {
        ok: true,
        id,
        cmd,
        audioId,
        variantIdx,
        variantSeed: seed,
        loopBgm: Boolean(loopBgm),
        isPrewarm: Boolean(isPrewarm),
        synthMs,
        catalogLoads,
        pcm,
      },
      [pcm.buffer],
    );
  } catch (err) {
    self.postMessage({
      ok: false,
      id,
      cmd,
      audioId,
      variantIdx,
      isPrewarm: Boolean(isPrewarm),
      error: String(err),
    });
  }
};

const drainPrewarmQueue = () => {
  if (prewarmRunning || prewarmQueue.length === 0) return;
  prewarmRunning = true;
  const step = async () => {
    const job = prewarmQueue.shift();
    if (!job) {
      prewarmRunning = false;
      return;
    }
    await synthAndPost({ ...job, cmd: "prewarm", isPrewarm: true });
    if (prewarmQueue.length > 0) {
      // Yield macrotask so any urgent live SFX synth message preempts background prewarming.
      setTimeout(step, 0);
    } else {
      prewarmRunning = false;
    }
  };
  setTimeout(step, 0);
};

self.onmessage = (ev) => {
  const data = ev.data || {};
  const cmd = data.cmd || (data.audioId ? "synth" : "");
  if (cmd === "prewarm" && Array.isArray(data.items)) {
    for (const item of data.items) {
      const audioId = item.audioId || item.audio_id;
      const variants = Math.max(1, Math.min(8, Number(item.variants) || 1));
      if (!audioId) continue;
      for (let v = 0; v < variants; v += 1) {
        const key = `${audioId}#${v}`;
        if (prewarmQueuedKeys.has(key)) continue;
        prewarmQueuedKeys.add(key);
        prewarmQueue.push({
          id: 0,
          audioId,
          variantIdx: v,
          variantSeed: v,
          loopBgm: false,
        });
      }
    }
    drainPrewarmQueue();
    return;
  }

  if (cmd === "synth" && data.audioId) {
    const variantIdx = Math.max(0, Number(data.variantIdx ?? data.variantSeed ?? 0) | 0);
    const variantSeed = Number(data.variantSeed ?? variantIdx) >>> 0;
    synthAndPost({
      id: data.id || 0,
      cmd: "synth",
      audioId: data.audioId,
      variantIdx,
      variantSeed,
      loopBgm: Boolean(data.loopBgm),
      isPrewarm: false,
    });
  }
};
