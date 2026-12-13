//! Zero-latency WebAudio & Native audio runtime helpers:
//! - Resident `OnceLock<AssetCatalog>` (eliminates 130+ YAML re-parsing per synth)
//! - Prioritized battle-entry prewarm manifest covering core SFX + active 20-unit roster skills
//! - Multi-variant rotation (`0..variants`) + `±4%` playback-rate jitter
//! - `32ms` anti-swallow dedup (`48ms` combos & `65ms` 5-target AOE preserved) + `6` cues/frame
//! - `-4.5 dB` BGM sidechain ducking envelope (`20ms` attack / `260ms` recovery)

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use game_data::GameData;
use serde::{Deserialize, Serialize};
use shared_proto::BattleSnapshot;

use crate::battle_scene::vfx_to_sfx;
use crate::catalog::AssetCatalog;

pub const SFX_DEDUP_WINDOW_MS: f64 = 32.0;
pub const MAX_SFX_EVENTS_PER_FRAME: usize = 6;
pub const SFX_PLAYBACK_RATE_JITTER: f32 = 0.04;
pub const BGM_DUCK_DB: f32 = -4.5;
pub const BGM_DUCK_TARGET_GAIN: f32 = 0.595_662_1;
pub const BGM_DUCK_ATTACK_SEC: f32 = 0.020;
pub const BGM_DUCK_RELEASE_SEC: f32 = 0.260;

static RESIDENT_EMBEDDED_CATALOG: OnceLock<Result<AssetCatalog, String>> = OnceLock::new();
static RESIDENT_CATALOG_LOADS: AtomicUsize = AtomicUsize::new(0);
#[allow(clippy::type_complexity)]
static RESIDENT_SFX_PCM_CACHE: OnceLock<Mutex<HashMap<(String, u32), Vec<f32>>>> = OnceLock::new();
const MAX_CACHED_WORKER_SFX_ENTRIES: usize = 128;
const MAX_CACHED_SFX_SAMPLES_INTERLEAVED: usize = 44_100 * 2 * 2; // <= 2.0s stereo SFX only

/// Return a process/Worker-resident `AssetCatalog` (audio blueprints parsed strictly once via `OnceLock`).
pub fn resident_embedded_catalog() -> Result<&'static AssetCatalog, String> {
    let res = RESIDENT_EMBEDDED_CATALOG.get_or_init(|| {
        RESIDENT_CATALOG_LOADS.fetch_add(1, Ordering::Relaxed);
        AssetCatalog::load_embedded_audio_only()
    });
    res.as_ref().map_err(Clone::clone)
}

/// Number of times the resident audio catalog parsed embedded YAML (always `<= 1`).
pub fn resident_embedded_catalog_load_count() -> usize {
    RESIDENT_CATALOG_LOADS.load(Ordering::Relaxed)
}

/// Synthesize interleaved stereo `f32` PCM (`[L0, R0, ...]`) via the resident `OnceLock` catalog
/// with a bounded in-Worker SFX PCM cache for zero-reparse, zero-resynth repeat requests.
pub fn synthesize_cached_interleaved_pcm(
    audio_id: &str,
    variant_seed: u32,
) -> Result<Vec<f32>, String> {
    let cache = RESIDENT_SFX_PCM_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (audio_id.to_string(), variant_seed);
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return Ok(hit.clone());
        }
    }
    let catalog = resident_embedded_catalog()?;
    let buf = catalog.synthesize_audio(audio_id, variant_seed as u64)?;
    let mut interleaved = Vec::with_capacity(buf.left.len() * 2);
    for (&l, &r) in buf.left.iter().zip(buf.right.iter()) {
        interleaved.push(l);
        interleaved.push(r);
    }
    if !audio_id.starts_with("bgm_") && interleaved.len() <= MAX_CACHED_SFX_SAMPLES_INTERLEAVED {
        if let Ok(mut guard) = cache.lock() {
            if guard.len() < MAX_CACHED_WORKER_SFX_ENTRIES {
                guard.insert(key, interleaved.clone());
            }
        }
    }
    Ok(interleaved)
}

/// Query declared `audio.variants` count from a blueprint (`1..=8`, defaulting to `1`).
pub fn audio_blueprint_variants(catalog: &AssetCatalog, audio_id: &str) -> u32 {
    let Some(bp) = catalog.get_audio_blueprint(audio_id) else {
        return 1;
    };
    let raw = bp
        .get_path("audio.variants")
        .and_then(|v| v.as_f64())
        .map(|n| n.round() as i64)
        .unwrap_or(1);
    raw.clamp(1, 8) as u32
}

/// Build `{ audio_id -> variants }` manifest for all embedded audio blueprints.
pub fn build_audio_variants_map(catalog: &AssetCatalog) -> BTreeMap<String, u32> {
    catalog
        .audio_ids()
        .map(|id| (id.to_string(), audio_blueprint_variants(catalog, id)))
        .collect()
}

/// Prioritized battle audio prewarm entry sent to the WebAudio Worker on battle entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioPrewarmEntry {
    pub audio_id: String,
    pub variants: u32,
    pub priority: u8,
}

/// Rich combat SFX cue carrying optional BGM sidechain ducking metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BattleSfxCue {
    pub audio_id: String,
    pub duck_bgm: bool,
    pub duck_db: f32,
    pub gain: f32,
}

impl BattleSfxCue {
    pub fn simple(audio_id: impl Into<String>) -> Self {
        Self::with_duck(audio_id, false, 1.0)
    }

    pub fn with_duck(audio_id: impl Into<String>, duck_bgm: bool, gain: f32) -> Self {
        let id = audio_id.into();
        let duck = duck_bgm || is_duck_trigger_sfx(&id);
        Self {
            audio_id: id,
            duck_bgm: duck,
            duck_db: if duck { BGM_DUCK_DB } else { 0.0 },
            gain: gain.clamp(0.1, 2.0),
        }
    }
}

/// Returns true for heavy-impact SFX IDs that inherently trigger `-4.5 dB` BGM sidechain ducking.
pub fn is_duck_trigger_sfx(audio_id: &str) -> bool {
    matches!(
        audio_id,
        "sfx_crit_burst" | "sfx_triple_combo" | "sfx_artifact_cast" | "sfx_shield_break"
    )
}

/// Convert decibels to linear gain (`db <= 0` => `<= 1.0`).
pub fn db_to_linear(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

/// Collect a deduplicated, priority-ordered prewarm list of battle SFX and their variant counts
/// covering universal impact cues + every active hero/pet unit's skills in the 20-unit battlefield.
pub fn collect_battle_prewarm_manifest(
    snapshot: Option<&BattleSnapshot>,
    data: &GameData,
    catalog: &AssetCatalog,
) -> Vec<AudioPrewarmEntry> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut push_id = |id: &str, priority: u8| {
        if !catalog.has_audio(id) || !seen.insert(id.to_string()) {
            return;
        }
        out.push(AudioPrewarmEntry {
            audio_id: id.to_string(),
            variants: audio_blueprint_variants(catalog, id),
            priority,
        });
    };

    const CORE_BATTLE_SFX: &[&str] = &[
        "sfx_hit_impact",
        "sfx_crit_burst",
        "sfx_sword_slash",
        "sfx_charge_focus",
        "sfx_buff_shield",
        "sfx_shield_break",
        "sfx_heal_aura",
        "sfx_parry_counter",
        "sfx_artifact_cast",
        "sfx_pet_summon",
        "sfx_revive_dew",
    ];
    for &id in CORE_BATTLE_SFX {
        push_id(id, 0);
    }

    if let Some(snap) = snapshot {
        let mut classes = BTreeSet::new();
        let mut has_pet = false;
        for u in &snap.units {
            if let Some(cid) = u.class_id {
                classes.insert(cid);
            }
            if u.is_pet {
                has_pet = true;
            }
        }
        for cid in classes {
            if let Some(cls) = data.classes.classes.iter().find(|c| c.id == cid) {
                for sk in &cls.skills {
                    push_id(vfx_to_sfx(&sk.vfx_asset_id), 1);
                }
            }
        }
        if has_pet {
            for &id in &[
                "sfx_pet_burn_ignite",
                "sfx_fire_lotus",
                "sfx_thunder_strike",
                "sfx_ice_cage",
            ] {
                push_id(id, 1);
            }
        }
    }

    const SECONDARY_COMBAT_SFX: &[&str] = &[
        "sfx_triple_combo",
        "sfx_sword_rain",
        "sfx_pierce_star",
        "sfx_thunder_strike",
        "sfx_fire_lotus",
        "sfx_seal_talisman",
        "sfx_ice_cage",
        "sfx_soul_chime",
        "sfx_antiheal_cut",
        "sfx_mana_drain",
        "sfx_lotus_wave",
        "sfx_phys_ward",
        "sfx_pet_burn_ignite",
    ];
    for &id in SECONDARY_COMBAT_SFX {
        push_id(id, 2);
    }

    out
}

/// Deterministic `±4%` playback-rate micro-jitter around `1.0` (`[0.96, 1.04]`).
pub fn compute_playback_rate_jitter(variant_idx: u32, play_seq: u64) -> f32 {
    const OFFSETS: [f32; 7] = [0.0, 0.024, -0.026, 0.038, -0.018, 0.014, -0.036];
    let idx = ((play_seq.wrapping_add(variant_idx as u64)) as usize) % OFFSETS.len();
    (1.0 + OFFSETS[idx]).clamp(1.0 - SFX_PLAYBACK_RATE_JITTER, 1.0 + SFX_PLAYBACK_RATE_JITTER)
}

/// Anti-swallow dedup + multi-variant round-robin dispatcher shared by Native & Web tests.
#[derive(Debug, Clone, Default)]
pub struct SfxDispatchGuard {
    last_played_ms: HashMap<String, f64>,
    variant_cursor: HashMap<String, u32>,
    play_seq: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SfxDispatchDecision {
    pub audio_id: String,
    pub variant_idx: u32,
    pub playback_rate: f32,
    pub duck_bgm: bool,
    pub duck_db: f32,
    pub gain: f32,
}

impl SfxDispatchGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn decide(
        &mut self,
        cue: &BattleSfxCue,
        variants: u32,
        now_ms: f64,
    ) -> Option<SfxDispatchDecision> {
        if let Some(&prev_ms) = self.last_played_ms.get(&cue.audio_id) {
            if now_ms >= prev_ms && (now_ms - prev_ms) < SFX_DEDUP_WINDOW_MS {
                return None;
            }
        }
        self.last_played_ms.insert(cue.audio_id.clone(), now_ms);
        let count = variants.max(1);
        let cursor = self.variant_cursor.entry(cue.audio_id.clone()).or_insert(0);
        let variant_idx = *cursor % count;
        *cursor = cursor.wrapping_add(1);
        let seq = self.play_seq;
        self.play_seq = self.play_seq.wrapping_add(1);
        Some(SfxDispatchDecision {
            audio_id: cue.audio_id.clone(),
            variant_idx,
            playback_rate: compute_playback_rate_jitter(variant_idx, seq),
            duck_bgm: cue.duck_bgm,
            duck_db: if cue.duck_bgm {
                if cue.duck_db < -0.1 { cue.duck_db } else { BGM_DUCK_DB }
            } else {
                0.0
            },
            gain: cue.gain,
        })
    }

    pub fn dispatch_frame_batch(
        &mut self,
        cues: &[BattleSfxCue],
        variants_lookup: &dyn Fn(&str) -> u32,
        now_ms: f64,
    ) -> Vec<SfxDispatchDecision> {
        let mut out = Vec::new();
        for cue in cues.iter().take(MAX_SFX_EVENTS_PER_FRAME) {
            if let Some(dec) = self.decide(cue, variants_lookup(&cue.audio_id), now_ms) {
                out.push(dec);
            }
        }
        out
    }
}

/// Smooth two-stage BGM sidechain ducking envelope (`20ms` attack to `-4.5 dB`, `260ms` recovery).
#[derive(Debug, Clone)]
pub struct BgmDuckEnvelope {
    phase: DuckPhase,
    current_gain: f32,
    start_gain: f32,
    target_gain: f32,
    elapsed_sec: f32,
    attack_sec: f32,
    release_sec: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DuckPhase {
    Idle,
    Attack,
    Release,
}

impl Default for BgmDuckEnvelope {
    fn default() -> Self {
        Self::new()
    }
}

impl BgmDuckEnvelope {
    pub fn new() -> Self {
        Self {
            phase: DuckPhase::Idle,
            current_gain: 1.0,
            start_gain: 1.0,
            target_gain: BGM_DUCK_TARGET_GAIN,
            elapsed_sec: 0.0,
            attack_sec: BGM_DUCK_ATTACK_SEC,
            release_sec: BGM_DUCK_RELEASE_SEC,
        }
    }

    pub fn trigger(&mut self, duck_db: f32) {
        let target = db_to_linear(duck_db.clamp(-12.0, -0.5));
        self.start_gain = self.current_gain;
        self.target_gain = target.min(self.current_gain);
        self.elapsed_sec = 0.0;
        self.phase = DuckPhase::Attack;
    }

    pub fn current_gain(&self) -> f32 {
        self.current_gain
    }

    pub fn is_active(&self) -> bool {
        self.phase != DuckPhase::Idle
    }

    pub fn tick(&mut self, dt_sec: f32) -> f32 {
        let dt = dt_sec.max(0.0);
        match self.phase {
            DuckPhase::Idle => self.current_gain = 1.0,
            DuckPhase::Attack => {
                self.elapsed_sec += dt;
                let t = (self.elapsed_sec / self.attack_sec.max(1e-4)).clamp(0.0, 1.0);
                self.current_gain = self.start_gain + (self.target_gain - self.start_gain) * t;
                if self.elapsed_sec >= self.attack_sec {
                    let overflow = self.elapsed_sec - self.attack_sec;
                    self.start_gain = self.target_gain;
                    self.current_gain = self.target_gain;
                    self.elapsed_sec = 0.0;
                    self.phase = DuckPhase::Release;
                    if overflow > 0.0 {
                        return self.tick(overflow);
                    }
                }
            }
            DuckPhase::Release => {
                self.elapsed_sec += dt;
                let t = (self.elapsed_sec / self.release_sec.max(1e-4)).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - t) * (1.0 - t);
                self.current_gain = self.start_gain + (1.0 - self.start_gain) * ease;
                if t >= 1.0 {
                    self.current_gain = 1.0;
                    self.phase = DuckPhase::Idle;
                }
            }
        }
        self.current_gain
    }
}
