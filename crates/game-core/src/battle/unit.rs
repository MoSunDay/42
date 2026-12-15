//! Combatant runtime state (`BattleUnit`) and serializable `BattleUnitInit`.

use std::collections::BTreeMap;

use game_data::{ClassId, FormationPos, GameData, Grade, PartyEffectKind};
use serde::{Deserialize, Serialize};
use shared_proto::{
    BattlePetMeta, BattleUnitSnapshot, CombatStats, DeathExitPolicy, EquippedAppearanceEntry,
    HeroAppearance, UnitRef, WildCaptureMeta,
};

use crate::artifacts::ArtifactLoadout;
use crate::battle::status::{
    matk_modifier_pct, mdef_modifier_pct, patk_modifier_pct, pdef_modifier_pct,
    speed_modifier_pct, StatusEffect,
};
use crate::battle::summons::BattlePetEntry;
use crate::battle::talents::SkillBuild;
use crate::medicines::{BattleMedicineTracker, MedicineTargetState};
use crate::pets::PetInstance;

pub const DEFAULT_MAX_RAGE: u16 = 150;

/// Serializable initialization record for a single combatant (slot `0..5` character, `5..10` pet).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleUnitInit {
    pub unit_ref: UnitRef,
    pub is_pet: bool,
    pub name: String,
    pub class_id: Option<ClassId>,
    pub asset_id: String,
    pub stats: CombatStats,
    pub initial_hp: Option<u32>,
    pub initial_mp: Option<u32>,
    pub initial_rage: u16,
    pub initial_shield: u32,
    pub initial_statuses: Vec<StatusEffect>,
    pub skill_build: Option<SkillBuild>,
    pub artifacts: ArtifactLoadout,
    pub pet_roster: Vec<BattlePetEntry>,
    #[serde(default)]
    pub pet_archetype_id: Option<String>,
    #[serde(default)]
    pub pet_traits: Vec<String>,
    #[serde(default)]
    pub pet_skills: Vec<String>,
    #[serde(default)]
    pub pet_grade: Option<Grade>,
    #[serde(default)]
    pub pet_rating_score: u16,
    #[serde(default)]
    pub pet_burn_active: bool,
    #[serde(default)]
    pub formation_pos: Option<FormationPos>,
    #[serde(default)]
    pub party_effect: PartyEffectKind,
    #[serde(default)]
    pub equipped_appearances: Vec<EquippedAppearanceEntry>,
    #[serde(default)]
    pub appearance: Option<HeroAppearance>,
    #[serde(default)]
    pub wild_pet_instance: Option<PetInstance>,
    #[serde(default)]
    pub wild_capture_meta: Option<WildCaptureMeta>,
    #[serde(default)]
    pub death_policy: DeathExitPolicy,
    #[serde(default)]
    pub role_tag: Option<String>,
    #[serde(default)]
    pub linked_group: Option<String>,
}

impl BattleUnitInit {
    pub fn hero(
        unit_ref: UnitRef,
        name: impl Into<String>,
        class_id: ClassId,
        asset_id: impl Into<String>,
        stats: CombatStats,
    ) -> Self {
        Self {
            unit_ref,
            is_pet: false,
            name: name.into(),
            class_id: Some(class_id),
            asset_id: asset_id.into(),
            stats,
            initial_hp: None,
            initial_mp: None,
            initial_rage: 30,
            initial_shield: 0,
            initial_statuses: Vec::new(),
            skill_build: Some(SkillBuild::base_only(class_id)),
            artifacts: ArtifactLoadout::new(),
            pet_roster: Vec::new(),
            pet_archetype_id: None,
            pet_traits: Vec::new(),
            pet_skills: Vec::new(),
            pet_grade: None,
            pet_rating_score: 0,
            pet_burn_active: false,
            formation_pos: None,
            party_effect: PartyEffectKind::Balanced,
            equipped_appearances: Vec::new(),
            appearance: None,
            wild_pet_instance: None,
            wild_capture_meta: None,
            death_policy: DeathExitPolicy::StayCorpse,
            role_tag: None,
            linked_group: None,
        }
    }

    pub fn with_death_policy(mut self, policy: DeathExitPolicy) -> Self {
        self.death_policy = policy;
        self
    }

    pub fn with_role_tag(mut self, tag: impl Into<String>) -> Self {
        self.role_tag = Some(tag.into());
        self
    }

    pub fn with_linked_group(mut self, group: impl Into<String>) -> Self {
        self.linked_group = Some(group.into());
        self
    }

    pub fn with_appearance(mut self, appearance: HeroAppearance) -> Self {
        self.appearance = Some(appearance);
        self
    }

    pub fn with_equipped_appearances(
        mut self,
        appearances: Vec<EquippedAppearanceEntry>,
    ) -> Self {
        self.equipped_appearances = appearances;
        self
    }

    pub fn with_formation_pos(mut self, pos: FormationPos) -> Self {
        self.formation_pos = Some(pos);
        self
    }

    pub fn with_party_effect(mut self, effect: PartyEffectKind) -> Self {
        self.party_effect = effect;
        self
    }

    pub fn with_formation(mut self, pos: FormationPos, effect: PartyEffectKind) -> Self {
        self.formation_pos = Some(pos);
        self.party_effect = effect;
        self
    }

    pub fn with_build(mut self, build: SkillBuild) -> Self {
        self.skill_build = Some(build);
        self
    }

    pub fn with_artifacts(mut self, artifacts: ArtifactLoadout) -> Self {
        self.artifacts = artifacts;
        self
    }

    /// Attach up to 20 carried pre-battle pets (assigned to loadout slots `0..len`, slot 0 auto-deploys at start).
    pub fn with_pet_roster(mut self, pets: Vec<PetInstance>) -> Self {
        self.pet_roster = pets
            .into_iter()
            .take(crate::pets::MAX_PET_LOADOUT_SLOTS)
            .enumerate()
            .map(|(idx, p)| BattlePetEntry::new(idx as u8, p))
            .collect();
        self
    }

    /// Attach up to 20 carried pre-battle pets preserving their exact `loadout_slot` indices (`0..20`).
    pub fn with_slotted_pet_roster(mut self, mut slotted: Vec<(u8, PetInstance)>) -> Self {
        slotted.sort_by_key(|(slot, _)| *slot);
        let mut seen = [false; crate::pets::MAX_PET_LOADOUT_SLOTS];
        let mut entries = Vec::new();
        for (slot, pet) in slotted {
            let idx = slot as usize;
            if idx < crate::pets::MAX_PET_LOADOUT_SLOTS && !seen[idx] {
                seen[idx] = true;
                entries.push(BattlePetEntry::new(slot, pet));
            }
        }
        self.pet_roster = entries;
        self
    }

    pub fn pet(
        unit_ref: UnitRef,
        name: impl Into<String>,
        asset_id: impl Into<String>,
        stats: CombatStats,
    ) -> Self {
        Self {
            unit_ref,
            is_pet: true,
            name: name.into(),
            class_id: None,
            asset_id: asset_id.into(),
            stats,
            initial_hp: None,
            initial_mp: None,
            initial_rage: 0,
            initial_shield: 0,
            initial_statuses: Vec::new(),
            skill_build: None,
            artifacts: ArtifactLoadout::new(),
            pet_roster: Vec::new(),
            pet_archetype_id: None,
            pet_traits: Vec::new(),
            pet_skills: Vec::new(),
            pet_grade: None,
            pet_rating_score: 0,
            pet_burn_active: false,
            formation_pos: None,
            party_effect: PartyEffectKind::Balanced,
            equipped_appearances: Vec::new(),
            appearance: None,
            wild_pet_instance: None,
            wild_capture_meta: None,
            death_policy: DeathExitPolicy::ExitOnDeath,
            role_tag: None,
            linked_group: None,
        }
    }

    /// Attach archetype metadata & traits onto a directly constructed pet unit.
    pub fn with_pet_meta(
        mut self,
        archetype_id: impl Into<String>,
        traits: Vec<String>,
    ) -> Self {
        self.pet_archetype_id = Some(archetype_id.into());
        self.pet_traits = traits;
        self
    }

    /// Attach structured v2 pet skill IDs (`<= 9` slots) onto a pet unit.
    pub fn with_pet_skills(mut self, skills: Vec<String>) -> Self {
        self.pet_skills = skills;
        self
    }

    /// Attach Pet System v2 Tiangan grade, 3-factor rating score & burn flag onto a pet unit.
    pub fn with_pet_rating(mut self, grade: Grade, rating_score: u16, burn_active: bool) -> Self {
        self.pet_grade = Some(grade);
        self.pet_rating_score = rating_score;
        self.pet_burn_active = burn_active;
        self
    }

    /// Attach capturable wild summon instance & capture metadata onto a pet unit.
    pub fn with_wild_capture(mut self, pet: PetInstance, meta: WildCaptureMeta) -> Self {
        self.wild_pet_instance = Some(pet);
        self.wild_capture_meta = Some(meta);
        self
    }
}

/// Outcome of applying incoming damage to a `BattleUnit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageResolution {
    pub hp_lost: u32,
    pub shield_absorbed: u32,
    pub survived_fatal_one_hp: bool,
    pub blessed_revived_hp: u32,
    pub defeated: bool,
    pub rage_gained: i16,
}

/// Live deterministic combatant inside `BattleEngine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleUnit {
    pub unit_ref: UnitRef,
    pub is_pet: bool,
    pub name: String,
    pub class_id: Option<ClassId>,
    pub asset_id: String,
    pub stats: CombatStats,
    pub hp: u32,
    pub mp: u32,
    pub rage: u16,
    pub max_rage: u16,
    pub shield: u32,
    pub alive: bool,
    pub survive_fatal_available: bool,
    #[serde(default)]
    pub pet_blessed_revive_available: bool,
    pub defending: bool,
    pub protecting: Option<UnitRef>,
    pub summons_used: u8,
    pub active_pet_loadout_slot: Option<u8>,
    pub pet_roster: Vec<BattlePetEntry>,
    #[serde(default)]
    pub pet_archetype_id: Option<String>,
    pub pet_traits: Vec<String>,
    #[serde(default)]
    pub pet_skills: Vec<String>,
    #[serde(default)]
    pub pet_grade: Option<Grade>,
    #[serde(default)]
    pub pet_rating_score: u16,
    #[serde(default)]
    pub pet_burn_active: bool,
    #[serde(default)]
    pub wraith_revive_turns: u8,
    #[serde(default)]
    pub pursuit_used_this_turn: bool,
    #[serde(default)]
    pub skill_cooldowns: BTreeMap<String, u8>,
    pub summoned_on_turn: u16,
    pub seal_dr_stacks: u8,
    pub pending_delayed_strike: Option<UnitRef>,
    pub skill_build: Option<SkillBuild>,
    pub artifacts: ArtifactLoadout,
    pub medicine_tracker: BattleMedicineTracker,
    pub statuses: Vec<StatusEffect>,
    #[serde(default)]
    pub formation_pos: FormationPos,
    #[serde(default)]
    pub party_effect: PartyEffectKind,
    #[serde(default)]
    pub party_dmg_dealt_pct: i16,
    #[serde(default)]
    pub party_dmg_taken_pct: i16,
    #[serde(default)]
    pub equipped_appearances: Vec<EquippedAppearanceEntry>,
    #[serde(default)]
    pub appearance: Option<HeroAppearance>,
    #[serde(default)]
    pub wild_pet_instance: Option<PetInstance>,
    #[serde(default)]
    pub wild_capture_meta: Option<WildCaptureMeta>,
    #[serde(default)]
    pub captured_by: Option<UnitRef>,
    #[serde(default)]
    pub death_policy: DeathExitPolicy,
    #[serde(default)]
    pub role_tag: Option<String>,
    #[serde(default)]
    pub linked_group: Option<String>,
    #[serde(default)]
    pub departed: bool,
    #[serde(default)]
    pub last_death_exorcised: bool,
}

impl BattleUnit {
    pub fn from_init(init: BattleUnitInit, data: &GameData) -> Self {
        let survive_fatal_available = init
            .class_id
            .and_then(|cid| data.class(cid))
            .map(|c| c.passive.survive_fatal_once)
            .unwrap_or(false);

        let mut stats = init.stats;
        let skill_build = init
            .skill_build
            .or_else(|| init.class_id.map(SkillBuild::base_only));

        // Apply passive stat talents (e.g., 灵虚「御风先机」: +3%/rank SPD, +2%/rank seal hit)
        if let Some(build) = &skill_build {
            let spd_rank = build.rank("lx_speed_mastery");
            if spd_rank > 0 {
                stats.spd =
                    (stats.spd as f32 * (1.0 + 0.03 * spd_rank as f32)).round() as u32;
                stats.seal_hit_pct = stats
                    .seal_hit_pct
                    .saturating_add((spd_rank as u16) * 2);
            }
            if build.rank("lx_seal_artifact") >= 2 || build.rank("lx_seal_medicine") >= 2 {
                stats.seal_hit_pct = stats.seal_hit_pct.saturating_add(5);
            }
        }

        // Apply 5-effect party modifiers strictly to characters only (pets always remain NEUTRAL)
        let effective_party_effect = if init.is_pet {
            PartyEffectKind::Balanced
        } else {
            init.party_effect
        };
        let party_mods =
            crate::formation::resolve_party_effect_modifiers(data, effective_party_effect, init.is_pet);
        stats = crate::formation::apply_party_effect_to_stats(stats, party_mods);
        let formation_pos = init
            .formation_pos
            .unwrap_or_else(|| FormationPos::default_for_slot(init.unit_ref.slot));

        let hp = init.initial_hp.unwrap_or(stats.hp).min(stats.hp);
        let mp = init.initial_mp.unwrap_or(stats.mp).min(stats.mp);
        let pet_blessed_revive_available = init
            .pet_traits
            .iter()
            .any(|t| t == "blessed_revive_low" || t == "blessed_revive_med");
        let statuses = init.initial_statuses;

        let mut unit = Self {
            unit_ref: init.unit_ref,
            is_pet: init.is_pet,
            name: init.name,
            class_id: init.class_id,
            asset_id: init.asset_id,
            stats,
            hp,
            mp,
            rage: init.initial_rage.min(DEFAULT_MAX_RAGE),
            max_rage: DEFAULT_MAX_RAGE,
            shield: init.initial_shield,
            alive: hp > 0,
            survive_fatal_available,
            pet_blessed_revive_available,
            defending: false,
            protecting: None,
            summons_used: 0,
            active_pet_loadout_slot: None,
            pet_roster: init.pet_roster,
            pet_archetype_id: init.pet_archetype_id,
            pet_traits: init.pet_traits,
            pet_skills: init.pet_skills,
            pet_grade: init.pet_grade,
            pet_rating_score: init.pet_rating_score,
            pet_burn_active: init.pet_burn_active,
            wraith_revive_turns: 0,
            pursuit_used_this_turn: false,
            skill_cooldowns: BTreeMap::new(),
            summoned_on_turn: 0,
            seal_dr_stacks: 0,
            pending_delayed_strike: None,
            skill_build,
            artifacts: init.artifacts,
            medicine_tracker: BattleMedicineTracker::new(),
            statuses,
            formation_pos,
            party_effect: effective_party_effect,
            party_dmg_dealt_pct: party_mods.dmg_dealt_pct,
            party_dmg_taken_pct: party_mods.dmg_taken_pct,
            equipped_appearances: init.equipped_appearances,
            appearance: init.appearance,
            wild_pet_instance: init.wild_pet_instance,
            wild_capture_meta: init.wild_capture_meta,
            captured_by: None,
            death_policy: if init.is_pet {
                DeathExitPolicy::ExitOnDeath
            } else {
                init.death_policy
            },
            role_tag: init.role_tag,
            linked_group: init.linked_group,
            departed: false,
            last_death_exorcised: false,
        };
        crate::battle::pet_skills::apply_pet_entry_passives(&mut unit);
        unit
    }

    /// Character outgoing damage multiplier from party effect (`Offense 1.15` / `DamageReduction 0.85`).
    /// Strictly `1.0` for summon pets.
    #[inline]
    pub fn party_damage_dealt_mult(&self) -> f32 {
        if self.is_pet {
            1.0
        } else {
            (1.0 + self.party_dmg_dealt_pct as f32 / 100.0).max(0.10)
        }
    }

    /// Character incoming damage multiplier from party effect (`Offense 1.15` / `DamageReduction 0.85`).
    /// Strictly `1.0` for summon pets.
    #[inline]
    pub fn party_damage_taken_mult(&self) -> f32 {
        if self.is_pet {
            1.0
        } else {
            (1.0 + self.party_dmg_taken_pct as f32 / 100.0).max(0.10)
        }
    }

    pub fn talent_rank(&self, talent_id: &str) -> u8 {
        self.skill_build
            .as_ref()
            .map(|b| b.rank(talent_id))
            .unwrap_or(0)
    }

    pub fn has_pet_trait(&self, trait_key: &str) -> bool {
        self.pet_traits.iter().any(|t| t == trait_key)
    }

    pub fn has_perception(&self) -> bool {
        crate::battle::pet_skills::unit_has_perception(self)
    }

    pub fn is_stealthed(&self) -> bool {
        crate::battle::status::is_stealthed(&self.statuses)
    }

    pub fn is_taunting(&self) -> bool {
        crate::battle::status::is_taunting(&self.statuses)
    }

    pub fn skill_cooldown(&self, skill_id: &str) -> u8 {
        self.skill_cooldowns.get(skill_id).copied().unwrap_or(0)
    }

    pub fn iron_shell_reduce_pct(&self) -> f32 {
        if crate::battle::pet_skills::general_family_tier(self, "p_iron_guard").is_none()
            && self.has_pet_trait("iron_shell")
        {
            12.0
        } else {
            0.0
        }
    }

    /// `(chance_pct, restored_hp_ratio)` for pet `金莲续命` or legacy `blessed_revive_*`.
    pub fn blessed_revive_params(&self) -> Option<(f32, f32)> {
        crate::battle::pet_skills::pet_revive_lotus_params(self, None)
    }

    pub fn effective_magic_crit_pct(&self) -> f32 {
        self.stats.crit_pct as f32 + crate::battle::status::magic_crit_bonus_pct(&self.statuses)
    }

    pub fn effective_speed(&self) -> f32 {
        let m = 1.0
            + (speed_modifier_pct(&self.statuses)
                + crate::battle::pet_skills::stealth_speed_bonus_pct(self))
                / 100.0;
        (self.stats.spd as f32 * m).max(1.0)
    }

    pub fn effective_patk(&self) -> f32 {
        let m = 1.0 + patk_modifier_pct(&self.statuses) / 100.0;
        (self.stats.patk as f32 * m).max(1.0)
    }

    pub fn effective_pdef(&self) -> f32 {
        let m = 1.0 + pdef_modifier_pct(&self.statuses) / 100.0;
        (self.stats.pdef as f32 * m).max(1.0)
    }

    pub fn effective_matk(&self) -> f32 {
        let m = 1.0 + matk_modifier_pct(&self.statuses) / 100.0;
        (self.stats.matk as f32 * m).max(1.0)
    }

    pub fn effective_mdef(&self) -> f32 {
        let m = 1.0 + mdef_modifier_pct(&self.statuses) / 100.0;
        (self.stats.mdef as f32 * m).max(1.0)
    }

    /// Add or subtract rage clamped to `[0, max_rage]`, returning the actual signed delta.
    pub fn change_rage(&mut self, delta: i16) -> i16 {
        let before = self.rage as i32;
        let after = (before + delta as i32).clamp(0, self.max_rage as i32);
        self.rage = after as u16;
        (after - before) as i16
    }

    /// Apply raw post-mitigation damage with shield absorption + overflow to HP + fatal 1-HP hook.
    pub fn apply_damage(&mut self, raw_damage: u32, grant_rage: bool) -> DamageResolution {
        self.apply_damage_with_blessed_roll(raw_damage, grant_rage, None)
    }

    /// Deterministic damage resolution supporting pet `blessed_revive_low`/`blessed_revive_med`
    /// when a pre-rolled `[0, 100)` deterministic RNG sample is supplied on lethal overflow.
    pub fn apply_damage_with_blessed_roll(
        &mut self,
        raw_damage: u32,
        grant_rage: bool,
        blessed_roll_pct: Option<f32>,
    ) -> DamageResolution {
        self.apply_damage_with_survival(
            raw_damage,
            grant_rage,
            blessed_roll_pct,
            None,
            crate::battle::pet_skills::SurvivalContext::default(),
        )
    }

    /// Full deterministic damage resolution supporting `济世` fatal 1-HP, `金莲续命` (`p_revive_lotus`),
    /// `留魂` (`p_last_stand`), `幽冥魂` (`p_undying_wraith`), and attacker counter skills (`断生`/`镇邪`).
    pub fn apply_damage_with_survival(
        &mut self,
        raw_damage: u32,
        grant_rage: bool,
        blessed_roll_pct: Option<f32>,
        last_stand_roll_pct: Option<f32>,
        ctx: crate::battle::pet_skills::SurvivalContext,
    ) -> DamageResolution {
        if !self.alive || raw_damage == 0 {
            return DamageResolution {
                hp_lost: 0,
                shield_absorbed: 0,
                survived_fatal_one_hp: false,
                blessed_revived_hp: 0,
                defeated: false,
                rage_gained: 0,
            };
        }

        let shield_absorbed = raw_damage.min(self.shield);
        self.shield = self.shield.saturating_sub(shield_absorbed);
        let overflow = raw_damage.saturating_sub(shield_absorbed);

        let mut hp_lost = 0u32;
        let mut survived_fatal_one_hp = false;
        let mut blessed_revived_hp = 0u32;
        let mut defeated = false;

        if overflow > 0 {
            if overflow >= self.hp {
                if self.survive_fatal_available && self.hp > 0 {
                    self.survive_fatal_available = false;
                    hp_lost = self.hp.saturating_sub(1);
                    self.hp = 1;
                    survived_fatal_one_hp = true;
                } else if let Some((chance_pct, hp_ratio)) =
                    crate::battle::pet_skills::pet_revive_lotus_params(
                        self,
                        ctx.attacker_judgment_tier,
                    )
                {
                    if blessed_roll_pct.is_some_and(|roll| roll < chance_pct) {
                        self.pet_blessed_revive_available = false;
                        hp_lost = self.hp;
                        let restored = ((self.stats.hp as f32) * hp_ratio)
                            .round()
                            .max(1.0) as u32;
                        self.hp = restored.min(self.stats.hp).max(1);
                        self.alive = true;
                        self.shield = 0;
                        blessed_revived_hp = self.hp;
                    } else if let Some(ls_chance) = crate::battle::pet_skills::pet_last_stand_chance(
                        self,
                        ctx.attacker_judgment_tier,
                    ) {
                        if last_stand_roll_pct.is_some_and(|roll| roll < ls_chance) {
                            hp_lost = self.hp.saturating_sub(1);
                            self.hp = 1;
                            survived_fatal_one_hp = true;
                        } else {
                            hp_lost = self.hp;
                            self.hp = 0;
                            self.alive = false;
                            self.shield = 0;
                            defeated = true;
                        }
                    } else {
                        hp_lost = self.hp;
                        self.hp = 0;
                        self.alive = false;
                        self.shield = 0;
                        defeated = true;
                    }
                } else if let Some(ls_chance) = crate::battle::pet_skills::pet_last_stand_chance(
                    self,
                    ctx.attacker_judgment_tier,
                ) {
                    if last_stand_roll_pct.is_some_and(|roll| roll < ls_chance) {
                        hp_lost = self.hp.saturating_sub(1);
                        self.hp = 1;
                        survived_fatal_one_hp = true;
                    } else {
                        hp_lost = self.hp;
                        self.hp = 0;
                        self.alive = false;
                        self.shield = 0;
                        defeated = true;
                    }
                } else {
                    hp_lost = self.hp;
                    self.hp = 0;
                    self.alive = false;
                    self.shield = 0;
                    defeated = true;
                }

                if defeated {
                    let was_wraith = crate::battle::pet_skills::is_undying_wraith(self);
                    self.last_death_exorcised = was_wraith && ctx.attacker_has_exorcism;
                    self.wraith_revive_turns = crate::battle::pet_skills::pet_wraith_revive_turns(
                        self,
                        ctx.attacker_has_exorcism,
                    )
                    .unwrap_or(0);
                }
            } else {
                self.hp -= overflow;
                hp_lost = overflow;
            }
        }

        let rage_gained = if grant_rage && self.alive && !self.is_pet && hp_lost > 0 {
            let ratio = hp_lost as f32 / self.stats.hp.max(1) as f32;
            let gain = (ratio * 55.0).round().clamp(2.0, 45.0) as i16;
            self.change_rage(gain)
        } else {
            0
        };

        DamageResolution {
            hp_lost,
            shield_absorbed,
            survived_fatal_one_hp,
            blessed_revived_hp,
            defeated,
            rage_gained,
        }
    }

    pub fn to_medicine_target(&self) -> MedicineTargetState {
        MedicineTargetState {
            unit_ref: self.unit_ref,
            hp: self.hp,
            max_hp: self.stats.hp,
            mp: self.mp,
            max_mp: self.stats.mp,
            alive: self.alive,
            statuses: self.statuses.iter().map(StatusEffect::to_view).collect(),
            tracker: self.medicine_tracker.clone(),
        }
    }

    pub fn sync_from_medicine_target(&mut self, state: &MedicineTargetState) {
        self.hp = state.hp.min(self.stats.hp);
        self.mp = state.mp.min(self.stats.mp);
        self.alive = state.alive;
        self.statuses = state
            .statuses
            .iter()
            .cloned()
            .map(StatusEffect::from_view)
            .collect();
        self.medicine_tracker = state.tracker.clone();
    }

    pub fn to_snapshot(&self) -> BattleUnitSnapshot {
        BattleUnitSnapshot {
            unit_ref: self.unit_ref,
            is_pet: self.is_pet,
            name: self.name.clone(),
            class_id: self.class_id,
            asset_id: self.asset_id.clone(),
            hp: self.hp,
            max_hp: self.stats.hp,
            mp: self.mp,
            max_mp: self.stats.mp,
            rage: self.rage,
            max_rage: self.max_rage,
            shield: self.shield,
            alive: self.alive,
            summons_used: self.summons_used,
            medicines_used: self.medicine_tracker.battle_used,
            turn_medicines_taken: self.medicine_tracker.turn_used,
            statuses: self.statuses.iter().map(StatusEffect::to_view).collect(),
            formation_pos: self.formation_pos,
            party_effect: self.party_effect,
            equipped_appearances: self.equipped_appearances.clone(),
            appearance: self.appearance.clone(),
            pet_meta: if self.is_pet {
                Some(BattlePetMeta {
                    skills: self.pet_skills.clone(),
                    grade: self.pet_grade,
                    rating_score: self.pet_rating_score,
                    burn_active: self.pet_burn_active,
                    wild_capture: self.wild_capture_meta.clone(),
                })
            } else {
                None
            },
            role_tag: self.role_tag.clone(),
            linked_group: self.linked_group.clone(),
            death_policy: self.death_policy,
        }
    }
}
