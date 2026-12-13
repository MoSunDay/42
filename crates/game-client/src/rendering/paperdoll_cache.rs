//! Dynamic 3D Paper-Doll Key Encoding, Real-Time Compilation & Bounded LRU Eviction.
//!
//! Pure functional helpers convert server-authoritative `EquippedAppearanceEntry` / `CharSnapshot`
//! slices into canonical `__paperdoll__:<hero_id>|slot=appearance_id:Grade[:B]...` keys that
//! `ProceduralMeshCache` compiles on demand and bounds via an LRU pool (default 128 combos),
//! propagating evicted keys to `WgpuRenderer` so both CPU & GPU memory stay strictly capped.

use std::collections::VecDeque;

use game_data::{EquipSlot, Grade};
use shared_proto::{
    decode_appearance_code, encode_appearance_code, extract_equipped_appearances, CharSnapshot,
    EquippedAppearanceEntry, HeroAppearance, HeroGender,
};
use xianforge_core::{
    apply_hero_appearance_patch, compose_character_with_equipment, paperdoll_cache_key,
    resolve_builtin_appearance, AssetModel, HeroAppearancePatch, PaperDollPieceSpec,
    PaperDollSlot, PaperDollTier,
};

use crate::catalog::AssetCatalog;

use super::render_core::{compile_model_to_gpu_mesh, CompiledMeshData};

/// Canonical prefix for dynamically composed 6-slot 3D paper-doll meshes in `ProceduralMeshCache`.
pub const PAPERDOLL_ASSET_PREFIX: &str = "__paperdoll__:";

/// Default upper bound on cached composed 3D paper-doll meshes (caps RAM & GPU VRAM in crowded maps).
pub const DEFAULT_PAPERDOLL_LRU_CAPACITY: usize = 128;

pub const fn equip_slot_to_paperdoll(slot: EquipSlot) -> PaperDollSlot {
    match slot {
        EquipSlot::Armor => PaperDollSlot::Armor,
        EquipSlot::Boots => PaperDollSlot::Boots,
        EquipSlot::Belt => PaperDollSlot::Belt,
        EquipSlot::Helmet => PaperDollSlot::Helmet,
        EquipSlot::Necklace => PaperDollSlot::Necklace,
        EquipSlot::Weapon => PaperDollSlot::Weapon,
    }
}

pub const fn grade_to_paperdoll(grade: Grade) -> PaperDollTier {
    match grade {
        Grade::Wu => PaperDollTier::Wu,
        Grade::Ding => PaperDollTier::Ding,
        Grade::Bing => PaperDollTier::Bing,
        Grade::Yi => PaperDollTier::Yi,
        Grade::Jia => PaperDollTier::Jia,
    }
}

/// Convert one replicated `EquippedAppearanceEntry` into a `PaperDollPieceSpec` using the embedded 36-style catalog.
pub fn appearance_entry_to_piece(entry: &EquippedAppearanceEntry) -> Option<PaperDollPieceSpec> {
    let mut spec = resolve_builtin_appearance(
        &entry.appearance_id,
        grade_to_paperdoll(entry.grade),
        entry.burn_active,
    )?;
    spec.slot = equip_slot_to_paperdoll(entry.slot);
    Some(spec)
}

/// Pure conversion from wire `HeroAppearance` to zero-dep `xianforge_core::HeroAppearancePatch`.
pub fn hero_appearance_to_patch(app: &HeroAppearance) -> HeroAppearancePatch {
    HeroAppearancePatch {
        is_female: app.gender == HeroGender::Female,
        hair_style: app.hair_style.clone(),
        hair_color: app.hair_color.clone(),
        skin_tone: app.skin_tone.clone(),
        face_shape: app.face_shape.clone(),
        eye_style: app.eye_style.clone(),
        eye_color: app.eye_color.clone(),
        brow_style: app.brow_style.clone(),
        mouth_style: app.mouth_style.clone(),
        face_width_pct: app.face_width_pct,
        chin_length_pct: app.chin_length_pct,
        eye_scale_pct: app.eye_scale_pct,
        eye_spacing_pct: app.eye_spacing_pct,
        brow_tilt_pct: app.brow_tilt_pct,
        lip_hue_idx: app.lip_hue_idx,
    }
}

/// Compute the `SceneDrawRequest.asset_id` for any hero + equipped appearances slice.
/// Returns `base_hero_id` verbatim when nothing is equipped (zero-overhead plain white under-robe!).
pub fn paperdoll_asset_key(
    base_hero_id: &str,
    entries: &[EquippedAppearanceEntry],
) -> String {
    paperdoll_asset_key_with_appearance(base_hero_id, None, entries)
}

/// Compute the `SceneDrawRequest.asset_id` combining base hero, optional custom gender/hair/face
/// sculpting (`HeroAppearance`), and 0..6 equipped 3D equipment slots.
pub fn paperdoll_asset_key_with_appearance(
    base_hero_id: &str,
    appearance: Option<&HeroAppearance>,
    entries: &[EquippedAppearanceEntry],
) -> String {
    let pieces: Vec<PaperDollPieceSpec> = entries
        .iter()
        .filter_map(appearance_entry_to_piece)
        .collect();
    if pieces.is_empty() {
        return match appearance {
            Some(app) => format!(
                "{PAPERDOLL_ASSET_PREFIX}{base_hero_id}@{}",
                encode_appearance_code(app)
            ),
            None => base_hero_id.to_string(),
        };
    }
    let hero_head = match appearance {
        Some(app) => format!("{base_hero_id}@{}", encode_appearance_code(app)),
        None => base_hero_id.to_string(),
    };
    format!(
        "{PAPERDOLL_ASSET_PREFIX}{}",
        paperdoll_cache_key(&hero_head, &pieces)
    )
}

/// Convenience helper deriving the live paper-doll `asset_id` directly from a player's `CharSnapshot`.
pub fn paperdoll_asset_key_for_char(me: &CharSnapshot) -> String {
    let entries = extract_equipped_appearances(&me.equipment);
    let custom_app = if !me.sect_chosen || me.hero_asset_id.starts_with("hero_plain_") {
        Some(&me.appearance)
    } else {
        None
    };
    paperdoll_asset_key_with_appearance(&me.hero_asset_id, custom_app, &entries)
}

/// Pure parser turning a `__paperdoll__:<hero_id>[@<app_code>]|slot=app_id:Grade[:B]...` key back
/// into `(hero_id, optional_appearance, pieces)`.
pub fn parse_paperdoll_asset_key_full(
    asset_id: &str,
) -> Option<(String, Option<HeroAppearance>, Vec<PaperDollPieceSpec>)> {
    let body = asset_id.strip_prefix(PAPERDOLL_ASSET_PREFIX)?;
    let mut segments = body.split('|');
    let head_raw = segments.next()?.trim();
    if head_raw.is_empty() {
        return None;
    }
    let (hero_id, appearance) = match head_raw.split_once('@') {
        Some((hid, code)) => (hid.trim(), decode_appearance_code(code)),
        None => (head_raw, None),
    };
    if hero_id.is_empty() {
        return None;
    }
    let mut pieces = Vec::new();
    for seg in segments {
        let Some((slot_str, rest)) = seg.split_once('=') else {
            continue;
        };
        let Some(slot) = PaperDollSlot::from_str_flex(slot_str) else {
            continue;
        };
        let mut parts = rest.split(':');
        let Some(app_id) = parts.next() else {
            continue;
        };
        let tier = parts
            .next()
            .map(PaperDollTier::from_str_flex)
            .unwrap_or(PaperDollTier::Wu);
        let burn_active = parts.next().is_some_and(|flag| flag == "B");
        if let Some(mut piece) = resolve_builtin_appearance(app_id, tier, burn_active) {
            piece.slot = slot;
            pieces.push(piece);
        }
    }
    Some((hero_id.to_string(), appearance, pieces))
}

/// Pure parser turning a `__paperdoll__:<hero_id>|slot=app_id:Grade[:B]...` key back into `(hero_id, pieces)`.
pub fn parse_paperdoll_asset_key(asset_id: &str) -> Option<(String, Vec<PaperDollPieceSpec>)> {
    let (hero_id, _, pieces) = parse_paperdoll_asset_key_full(asset_id)?;
    Some((hero_id, pieces))
}

/// Compile a `__paperdoll__:...` asset key on demand against the embedded `AssetCatalog`.
pub fn compile_paperdoll_from_key(
    catalog: &AssetCatalog,
    asset_id: &str,
) -> Result<(AssetModel, CompiledMeshData), String> {
    let (hero_id, appearance, pieces) = parse_paperdoll_asset_key_full(asset_id)
        .ok_or_else(|| format!("Invalid paperdoll asset key: '{asset_id}'"))?;
    let resolved_bp = catalog.resolve_visual(&hero_id)?;
    let effective_bp = match appearance {
        Some(ref app) => apply_hero_appearance_patch(&resolved_bp, &hero_appearance_to_patch(app)),
        None => resolved_bp,
    };
    let mut model = compose_character_with_equipment(&effective_bp, &pieces)?;
    model.asset_id = asset_id.to_string();
    let gpu_mesh = compile_model_to_gpu_mesh(&model);
    Ok((model, gpu_mesh))
}

/// Lightweight bounded LRU recency tracker dedicated to dynamically composed paper-doll entries.
#[derive(Debug)]
pub struct PaperdollLruTracker {
    order: VecDeque<String>,
    capacity: usize,
    evicted_gpu_keys: Vec<String>,
    pub eviction_count: u64,
}

impl Default for PaperdollLruTracker {
    fn default() -> Self {
        Self::new(DEFAULT_PAPERDOLL_LRU_CAPACITY)
    }
}

impl PaperdollLruTracker {
    pub fn new(capacity: usize) -> Self {
        Self {
            order: VecDeque::new(),
            capacity: capacity.max(1),
            evicted_gpu_keys: Vec::new(),
            eviction_count: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Mark an existing paper-doll key as most-recently-used (`O(cap)` with cap <= 128, negligible!).
    pub fn touch(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            if let Some(item) = self.order.remove(pos) {
                self.order.push_back(item);
            }
        }
    }

    /// Record a newly inserted paper-doll key and return any evicted LRU keys to drop from RAM & GPU.
    pub fn record_insert(&mut self, key: String) -> Vec<String> {
        if let Some(pos) = self.order.iter().position(|k| k == &key) {
            self.order.remove(pos);
        }
        self.order.push_back(key);
        let mut evicted = Vec::new();
        while self.order.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.eviction_count += 1;
                self.evicted_gpu_keys.push(oldest.clone());
                evicted.push(oldest);
            }
        }
        evicted
    }

    /// Drain pending GPU eviction keys so `WgpuRenderer` can release stale GPU vertex/index buffers.
    pub fn drain_evicted_gpu_keys(&mut self) -> Vec<String> {
        std::mem::take(&mut self.evicted_gpu_keys)
    }
}
