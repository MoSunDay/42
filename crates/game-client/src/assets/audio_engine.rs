//! Zero-WAV real-time physical-modeling Guofeng audio engine (Native + WASM compatible).
//!
//! Synthesizes seamless looping BGM and deterministic multi-variant SFX directly in memory
//! from KB-sized YAML scores via `xianforge_core::audio`, with a crossfading BGM deck,
//! 16-voice polyphonic SFX mixer, soft limiter, and non-blocking native background worker thread.

use std::collections::HashMap;
use std::sync::Arc;

use xianforge_core::audio::SAMPLE_RATE;
use xianforge_core::AudioBuffer;

use crate::assets::audio_runtime::{
    audio_blueprint_variants, BattleSfxCue, BgmDuckEnvelope, SfxDispatchGuard,
};
use crate::catalog::AssetCatalog;

pub const AUDIO_SAMPLE_RATE: u32 = SAMPLE_RATE;
pub const MAX_SFX_VOICES: usize = 16;

#[derive(Debug, Clone)]
struct BgmDeck {
    id: String,
    buffer: Arc<AudioBuffer>,
    cursor: usize,
}

#[derive(Debug, Clone)]
struct SfxVoice {
    buffer: Arc<AudioBuffer>,
    cursor: usize,
    gain: f32,
}

/// Real-time stereo PCM mixer driven strictly by procedural `xianforge-core` buffers (zero `.wav` files).
pub struct ProceduralAudioEngine {
    pub master_gain: f32,
    pub bgm_gain: f32,
    pub sfx_gain: f32,
    cache: HashMap<(String, u64), Arc<AudioBuffer>>,
    active_bgm: Option<BgmDeck>,
    fading_out_bgm: Option<(BgmDeck, f32, f32)>, // (deck, elapsed_sec, duration_sec)
    sfx_voices: Vec<SfxVoice>,
    sfx_variant_counter: u64,
    bgm_duck: BgmDuckEnvelope,
    sfx_guard: SfxDispatchGuard,
    pub total_frames_mixed: u64,
}

impl Default for ProceduralAudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ProceduralAudioEngine {
    pub fn new() -> Self {
        Self {
            master_gain: 0.88,
            bgm_gain: 0.72,
            sfx_gain: 0.92,
            cache: HashMap::new(),
            active_bgm: None,
            fading_out_bgm: None,
            sfx_voices: Vec::with_capacity(MAX_SFX_VOICES),
            sfx_variant_counter: 0,
            bgm_duck: BgmDuckEnvelope::new(),
            sfx_guard: SfxDispatchGuard::new(),
            total_frames_mixed: 0,
        }
    }

    pub fn cached_tracks(&self) -> usize {
        self.cache.len()
    }

    pub fn active_bgm_id(&self) -> Option<&str> {
        self.active_bgm.as_ref().map(|d| d.id.as_str())
    }

    pub fn active_sfx_voices(&self) -> usize {
        self.sfx_voices.len()
    }

    /// Insert an already-synthesized stereo buffer (e.g. delivered asynchronously by a background thread / Web Worker).
    pub fn insert_synthesized(&mut self, id: impl Into<String>, variant_seed: u64, buf: AudioBuffer) {
        self.cache.insert((id.into(), variant_seed), Arc::new(buf));
    }

    /// Ensure an audio blueprint is synthesized & cached synchronously (useful on first demand or in WASM worker).
    pub fn ensure_synthesized(
        &mut self,
        catalog: &AssetCatalog,
        id: &str,
        variant_seed: u64,
    ) -> Result<Arc<AudioBuffer>, String> {
        let key = (id.to_string(), variant_seed);
        if let Some(existing) = self.cache.get(&key) {
            return Ok(Arc::clone(existing));
        }
        let buf = catalog.synthesize_audio(id, variant_seed)?;
        let arc = Arc::new(buf);
        self.cache.insert(key, Arc::clone(&arc));
        Ok(arc)
    }

    /// Switch looping BGM with smooth crossfade (`crossfade_sec`).
    pub fn play_bgm_from_cache(&mut self, id: &str, crossfade_sec: f32) -> Result<(), String> {
        if self.active_bgm.as_ref().is_some_and(|d| d.id == id) {
            return Ok(());
        }
        let buf = self
            .cache
            .get(&(id.to_string(), 0))
            .cloned()
            .ok_or_else(|| format!("BGM '{id}' not synthesized in cache yet"))?;
        if let Some(prev) = self.active_bgm.take() {
            if crossfade_sec > 0.005 {
                self.fading_out_bgm = Some((prev, 0.0, crossfade_sec));
            }
        }
        self.active_bgm = Some(BgmDeck {
            id: id.to_string(),
            buffer: buf,
            cursor: 0,
        });
        Ok(())
    }

    /// Synthesize (if uncached) and start looping BGM immediately.
    pub fn play_bgm(
        &mut self,
        catalog: &AssetCatalog,
        id: &str,
        crossfade_sec: f32,
    ) -> Result<(), String> {
        self.ensure_synthesized(catalog, id, 0)?;
        self.play_bgm_from_cache(id, crossfade_sec)
    }

    /// Trigger a polyphonic SFX voice from cache (auto-cycling deterministic variants `0..3`).
    pub fn trigger_sfx_from_cache(&mut self, id: &str, variant_seed: u64, gain: f32) -> Result<(), String> {
        let buf = self
            .cache
            .get(&(id.to_string(), variant_seed))
            .or_else(|| self.cache.get(&(id.to_string(), 0)))
            .cloned()
            .ok_or_else(|| format!("SFX '{id}' not synthesized in cache yet"))?;
        if self.sfx_voices.len() >= MAX_SFX_VOICES {
            self.sfx_voices.remove(0);
        }
        self.sfx_voices.push(SfxVoice {
            buffer: buf,
            cursor: 0,
            gain: gain.clamp(0.0, 2.0),
        });
        Ok(())
    }

    /// Trigger smooth `-4.5 dB` BGM sidechain ducking (`20ms` attack / `260ms` recovery).
    pub fn trigger_bgm_duck(&mut self, duck_db: f32) {
        self.bgm_duck.trigger(duck_db);
    }

    /// Current linear BGM sidechain duck multiplier (`1.0` when idle, `~0.5957` at `-4.5 dB` peak).
    pub fn current_bgm_duck_gain(&self) -> f32 {
        self.bgm_duck.current_gain()
    }

    /// Trigger an SFX cue with `32ms` anti-swallow dedup, multi-variant cycling & optional BGM ducking.
    pub fn trigger_sfx_cue(
        &mut self,
        catalog: &AssetCatalog,
        cue: &BattleSfxCue,
        now_ms: f64,
    ) -> Result<bool, String> {
        let variants = audio_blueprint_variants(catalog, &cue.audio_id);
        let Some(dec) = self.sfx_guard.decide(cue, variants, now_ms) else {
            return Ok(false);
        };
        if dec.duck_bgm {
            self.bgm_duck.trigger(dec.duck_db);
        }
        self.ensure_synthesized(catalog, &dec.audio_id, dec.variant_idx as u64)?;
        self.trigger_sfx_from_cache(&dec.audio_id, dec.variant_idx as u64, dec.gain)?;
        Ok(true)
    }

    /// Synthesize (if uncached) and trigger an SFX voice with deterministic pitch/timbre variation.
    pub fn trigger_sfx(
        &mut self,
        catalog: &AssetCatalog,
        id: &str,
        gain: f32,
    ) -> Result<(), String> {
        let variants = audio_blueprint_variants(catalog, id).max(1) as u64;
        let variant = self.sfx_variant_counter % variants;
        self.sfx_variant_counter = self.sfx_variant_counter.wrapping_add(1);
        self.ensure_synthesized(catalog, id, variant)?;
        self.trigger_sfx_from_cache(id, variant, gain)
    }

    /// Pull interleaved stereo `f32` frames (`[L0, R0, L1, R1, ...]`) suitable for direct
    /// `cpal` desktop audio callbacks or WASM `AudioWorklet` output buffers.
    pub fn mix_interleaved_f32(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        let dt = 1.0 / (AUDIO_SAMPLE_RATE as f32);

        for f in 0..frames {
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            let duck_mult = self.bgm_duck.tick(dt);

            // 1. Outgoing crossfade BGM deck
            let mut fade_in_factor = 1.0f32;
            let mut clear_fade = false;
            if let Some((ref mut prev, ref mut elapsed, dur)) = self.fading_out_bgm {
                let t = (*elapsed / dur.max(1e-4)).clamp(0.0, 1.0);
                let out_g = (1.0 - t) * self.bgm_gain * duck_mult;
                fade_in_factor = t;
                let len = prev.buffer.left.len();
                if len > 0 {
                    let idx = prev.cursor % len;
                    l += prev.buffer.left[idx] * out_g;
                    r += prev.buffer.right[idx] * out_g;
                    prev.cursor = (idx + 1) % len;
                }
                *elapsed += dt;
                if *elapsed >= dur {
                    clear_fade = true;
                }
            }
            if clear_fade {
                self.fading_out_bgm = None;
            }

            // 2. Active seamless-looping BGM deck
            if let Some(ref mut deck) = self.active_bgm {
                let len = deck.buffer.left.len();
                if len > 0 {
                    let idx = deck.cursor % len;
                    let g = self.bgm_gain * fade_in_factor * duck_mult;
                    l += deck.buffer.left[idx] * g;
                    r += deck.buffer.right[idx] * g;
                    deck.cursor = (idx + 1) % len;
                }
            }

            // 3. Polyphonic SFX voices with automatic dynamic attenuation to prevent 5-target AOE muddiness
            let active_sfx = self.sfx_voices.len();
            let poly_duck = if active_sfx > 3 {
                1.0 / (1.0 + 0.16 * (active_sfx - 3) as f32)
            } else {
                1.0
            };
            for v in &mut self.sfx_voices {
                if v.cursor < v.buffer.left.len() {
                    let g = self.sfx_gain * v.gain * poly_duck;
                    l += v.buffer.left[v.cursor] * g;
                    r += v.buffer.right[v.cursor] * g;
                    v.cursor += 1;
                }
            }
            self.sfx_voices.retain(|v| v.cursor < v.buffer.left.len());

            // 4. Master gain + smooth soft-clip limiter (zero digital clipping!)
            out[f * 2] = (l * self.master_gain).tanh();
            out[f * 2 + 1] = (r * self.master_gain).tanh();
        }
        self.total_frames_mixed += frames as u64;
    }
}

/// Non-blocking native background thread synthesizing YAML BGM/SFX scores off the 60 FPS render thread.
#[cfg(not(target_arch = "wasm32"))]
pub struct AudioSynthWorker {
    tx: std::sync::mpsc::Sender<SynthJob>,
    rx: std::sync::mpsc::Receiver<SynthResult>,
}

#[cfg(not(target_arch = "wasm32"))]
struct SynthJob {
    id: String,
    variant_seed: u64,
    auto_play_bgm: bool,
    crossfade_sec: f32,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct SynthResult {
    pub id: String,
    pub variant_seed: u64,
    pub auto_play_bgm: bool,
    pub crossfade_sec: f32,
    pub buffer: Result<AudioBuffer, String>,
}

#[cfg(not(target_arch = "wasm32"))]
impl AudioSynthWorker {
    pub fn spawn(catalog: Arc<AssetCatalog>) -> Self {
        let (job_tx, job_rx) = std::sync::mpsc::channel::<SynthJob>();
        let (res_tx, res_rx) = std::sync::mpsc::channel::<SynthResult>();
        std::thread::Builder::new()
            .name("xianmeng-audio-synth".into())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let buffer = catalog.synthesize_audio(&job.id, job.variant_seed);
                    if res_tx
                        .send(SynthResult {
                            id: job.id,
                            variant_seed: job.variant_seed,
                            auto_play_bgm: job.auto_play_bgm,
                            crossfade_sec: job.crossfade_sec,
                            buffer,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .expect("spawn audio synth worker thread");
        Self { tx: job_tx, rx: res_rx }
    }

    pub fn request_bgm(&self, id: impl Into<String>, crossfade_sec: f32) {
        let _ = self.tx.send(SynthJob {
            id: id.into(),
            variant_seed: 0,
            auto_play_bgm: true,
            crossfade_sec,
        });
    }

    pub fn request_sfx(&self, id: impl Into<String>, variant_seed: u64) {
        let _ = self.tx.send(SynthJob {
            id: id.into(),
            variant_seed,
            auto_play_bgm: false,
            crossfade_sec: 0.0,
        });
    }

    /// Drain completed synthesized buffers into `engine` without blocking the frame loop.
    pub fn poll_into(&self, engine: &mut ProceduralAudioEngine) -> usize {
        let mut count = 0usize;
        while let Ok(res) = self.rx.try_recv() {
            if let Ok(buf) = res.buffer {
                engine.insert_synthesized(&res.id, res.variant_seed, buf);
                if res.auto_play_bgm {
                    let _ = engine.play_bgm_from_cache(&res.id, res.crossfade_sec);
                }
                count += 1;
            }
        }
        count
    }

    /// Blocking wait for the next synthesized result (handy for deterministic startup prewarm/tests).
    pub fn recv_into(&self, engine: &mut ProceduralAudioEngine) -> Result<String, String> {
        let res = self.rx.recv().map_err(|e| format!("Audio worker disconnected: {e}"))?;
        let buf = res.buffer?;
        let id = res.id.clone();
        engine.insert_synthesized(&res.id, res.variant_seed, buf);
        if res.auto_play_bgm {
            engine.play_bgm_from_cache(&res.id, res.crossfade_sec)?;
        }
        Ok(id)
    }
}
