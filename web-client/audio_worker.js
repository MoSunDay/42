// Dedicated Web Worker running xianforge-core physical-modeling Guofeng audio synthesis
// off the main 60 FPS browser render thread (zero .wav files, zero frame hitches).

let wasmReady = null;
let wasmMod = null;

async function ensureWasm() {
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
}

self.onmessage = async (ev) => {
  const { cmd, audioId, variantSeed = 0, loopBgm = false } = ev.data || {};
  if (cmd !== "synth" || !audioId) return;
  try {
    const mod = await ensureWasm();
    const pcm = mod.wasm_synthesize_audio_pcm(audioId, variantSeed >>> 0);
    // Zero-copy ArrayBuffer transfer back to main thread AudioContext
    self.postMessage({ ok: true, audioId, loopBgm, pcm }, [pcm.buffer]);
  } catch (err) {
    self.postMessage({ ok: false, audioId, error: String(err) });
  }
};
