//! Full-mechanics 10v10 character & 5-pet speed-tuned loadout builder.
//!
//! Assembles production-faithful combatants using `crates/game-core` builders:
//! - 6 equipment slots (C/B/A/S deterministic ranges + 10 sub-affixes with optional focus)
//! - 6 gem kinds (Lv1..=6 safe / Lv7..=10 potential activation +12%..+50%)
//! - 4 enlightenment schools (individual stat rolls + 2/4/6-piece resonance)
//! - 6-point specialization `SkillBuild` routes (including exclusive branch unlocks)
//! - Up to 10 equipped tactical artifacts drawn from all 24 canonical artifacts
//! - Full 5-slot summon pet roster with optional speed-tuning calibration

use std::collections::BTreeMap;

use game_core::{
    activate_potential, compute_character_stats, compute_pet_stats, generate_equipment,
    generate_pet, resolve_enlightenment_preview, roll_enlightenment_preview, socket_gem,
    ArtifactInstance, ArtifactLoadout, BattleUnitInit, CoreError, DeterministicRng,
    EnlightenmentStoneInventory, GemInventory, PetInstance, SkillBuild,
};
use game_data::{
    ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind, Grade, StatKind,
};
use serde::{Deserialize, Serialize};
use shared_proto::{AffixRoll, BattleSide, CombatStats, EquipSnapshot, TalentAllocation, UnitRef};

/// Standard progression & guild-war gear tiers spanning C-grade entry through Potential Lv10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GearTierPreset {
    StarterC,
    StandardB,
    SafeLv6,
    PotentialLv7,
    PotentialLv8,
    PotentialLv9,
    PotentialLv10,
}

impl GearTierPreset {
    pub const fn equip_grade(self) -> Grade {
        match self {
            Self::StarterC => Grade::Ding,
            Self::StandardB => Grade::Bing,
            Self::SafeLv6 | Self::PotentialLv7 => Grade::Yi,
            Self::PotentialLv8 | Self::PotentialLv9 | Self::PotentialLv10 => Grade::Jia,
        }
    }

    pub const fn gem_level(self) -> u8 {
        match self {
            Self::StarterC => 3,
            Self::StandardB => 5,
            Self::SafeLv6 => 6,
            Self::PotentialLv7 => 7,
            Self::PotentialLv8 => 8,
            Self::PotentialLv9 => 9,
            Self::PotentialLv10 => 10,
        }
    }

    pub const fn pet_grade(self) -> Grade {
        match self {
            Self::StarterC => Grade::Ding,
            Self::StandardB => Grade::Bing,
            Self::SafeLv6 | Self::PotentialLv7 => Grade::Yi,
            Self::PotentialLv8 | Self::PotentialLv9 | Self::PotentialLv10 => Grade::Jia,
        }
    }

    pub const fn enlightenment_grade(self) -> Grade {
        self.equip_grade()
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::StarterC => "Starter C (Lv3 Safe)",
            Self::StandardB => "Standard B (Lv5 Safe)",
            Self::SafeLv6 => "Safe Lv6 (Grade A)",
            Self::PotentialLv7 => "Potential Lv7 (Grade A, +12%)",
            Self::PotentialLv8 => "Potential Lv8 (Grade S, +22%)",
            Self::PotentialLv9 => "Potential Lv9 (Grade S, +35%)",
            Self::PotentialLv10 => "Potential Lv10 (Grade S, +50%)",
        }
    }
}

/// Optional sub-affix hunting strategy for equipment generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AffixFocus {
    /// Organic pure random sub-affixes rolled by `generate_equipment`.
    Random,
    /// Prioritize speed + seal hit + HP/defenses (1st-speed sealer).
    SpeedControl,
    /// Prioritize physical attack + crit + speed.
    PhysicalBurst,
    /// Prioritize magic attack + crit + MP/mdef.
    MagicBurst,
    /// Prioritize HP + pdef/mdef + seal resist + speed.
    TankSustain,
}

/// Enlightenment 6-slot allocation pattern exercising 2/4/6-piece resonance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnlightenmentPlan {
    None,
    FullSet6(EnlightenmentSchool),
    Split4And2 {
        major: EnlightenmentSchool,
        minor: EnlightenmentSchool,
    },
    Split2x3 {
        first: EnlightenmentSchool,
        second: EnlightenmentSchool,
        third: EnlightenmentSchool,
    },
}

impl EnlightenmentPlan {
    pub fn default_for_class(class_id: ClassId) -> Self {
        match class_id {
            ClassId::Lingxu => Self::Split4And2 {
                major: EnlightenmentSchool::Jifeng,
                minor: EnlightenmentSchool::Qinglian,
            },
            ClassId::Tianjian => Self::FullSet6(EnlightenmentSchool::Yanyang),
            ClassId::Xuanlei => Self::FullSet6(EnlightenmentSchool::Youming),
            ClassId::Jishi => Self::FullSet6(EnlightenmentSchool::Qinglian),
        }
    }

    pub fn school_for_slot(self, slot_index: usize) -> Option<EnlightenmentSchool> {
        match self {
            Self::None => None,
            Self::FullSet6(s) => Some(s),
            Self::Split4And2 { major, minor } => {
                if slot_index < 4 {
                    Some(major)
                } else {
                    Some(minor)
                }
            }
            Self::Split2x3 {
                first,
                second,
                third,
            } => match slot_index / 2 {
                0 => Some(first),
                1 => Some(second),
                _ => Some(third),
            },
        }
    }
}

/// Validated 6-point specialization talent routes for all 4 classes (including exclusive forks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TalentRoutePreset {
    // Lingxu
    LxSealArtifactSpeed,
    LxSealMedicineSpeed,
    LxSpeedThunder,
    // Tianjian
    TjSingleBurst,
    TjAoeShred,
    TjCounterGuard,
    // Xuanlei
    XlAoeManaBurn,
    XlSingleBurstCombo,
    XlWardControl,
    // Jishi
    JsGroupHealPhysWard,
    JsSingleHealPhysWard,
    JsLotusWrathHybrid,
}

impl TalentRoutePreset {
    pub const fn default_for_class(class_id: ClassId) -> Self {
        match class_id {
            ClassId::Lingxu => Self::LxSealArtifactSpeed,
            ClassId::Tianjian => Self::TjSingleBurst,
            ClassId::Xuanlei => Self::XlAoeManaBurn,
            ClassId::Jishi => Self::JsGroupHealPhysWard,
        }
    }

    pub fn allocations(self) -> Vec<TalentAllocation> {
        let pairs: &[(&str, u8)] = match self {
            Self::LxSealArtifactSpeed => &[
                ("lx_seal_artifact", 2),
                ("lx_speed_mastery", 3),
                ("lx_thunder_focus", 1),
            ],
            Self::LxSealMedicineSpeed => &[
                ("lx_seal_medicine", 2),
                ("lx_speed_mastery", 3),
                ("lx_thunder_focus", 1),
            ],
            Self::LxSpeedThunder => &[("lx_speed_mastery", 3), ("lx_thunder_focus", 3)],
            Self::TjSingleBurst => &[
                ("tj_single_focus", 3),
                ("tj_execute_fury", 2),
                ("tj_guard_mastery", 1),
            ],
            Self::TjAoeShred => &[
                ("tj_aoe_focus", 3),
                ("tj_aoe_shred", 2),
                ("tj_single_focus", 1),
            ],
            Self::TjCounterGuard => &[
                ("tj_guard_mastery", 2),
                ("tj_single_focus", 3),
                ("tj_execute_fury", 1),
            ],
            Self::XlAoeManaBurn => &[
                ("xl_aoe_focus", 3),
                ("xl_mana_burn", 2),
                ("xl_combo_surge", 1),
            ],
            Self::XlSingleBurstCombo => &[
                ("xl_single_burst", 3),
                ("xl_combo_surge", 2),
                ("xl_aoe_focus", 1),
            ],
            Self::XlWardControl => &[
                ("xl_magic_ward", 2),
                ("xl_aoe_focus", 3),
                ("xl_mana_burn", 1),
            ],
            Self::JsGroupHealPhysWard => &[
                ("js_group_heal", 3),
                ("js_phys_immune_ward", 2),
                ("js_single_heal", 1),
            ],
            Self::JsSingleHealPhysWard => &[
                ("js_single_heal", 3),
                ("js_phys_immune_ward", 2),
                ("js_group_heal", 1),
            ],
            Self::JsLotusWrathHybrid => &[
                ("js_group_heal", 3),
                ("js_magic_aoe_wrath", 2),
                ("js_single_heal", 1),
            ],
        };
        pairs
            .iter()
            .map(|(id, rank)| TalentAllocation {
                talent_id: (*id).to_string(),
                rank: *rank,
            })
            .collect()
    }
}

/// 5-slot summon pet roster specification with optional speed-tuning relative to master speed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PetRosterSpec {
    /// Ordered archetype IDs for slots 0..5 (slot 0 auto-deploys at Turn 1).
    pub archetype_ids: Vec<String>,
    pub pet_grade: Grade,
    /// When true, calibrates `pet_yunling` aptitude within its legal grade range to stay just
    /// faster than master (`master_spd * 1.06`) when achievable without breaking grade bounds.
    pub speed_tune_support: bool,
}

impl PetRosterSpec {
    pub fn default_for_class(class_id: ClassId, pet_grade: Grade) -> Self {
        let archetype_ids = match class_id {
            ClassId::Lingxu => vec![
                "pet_yunling",
                "pet_moyu_golem",
                "pet_xuanjia_turtle",
                "pet_jiuwei_fox",
                "pet_cangyuan_chi",
            ],
            ClassId::Tianjian => vec![
                "pet_cangyuan_chi",
                "pet_yunling",
                "pet_moyu_golem",
                "pet_jiuwei_fox",
                "pet_xuanjia_turtle",
            ],
            ClassId::Xuanlei => vec![
                "pet_jiuwei_fox",
                "pet_yunling",
                "pet_xuanjia_turtle",
                "pet_cangyuan_chi",
                "pet_moyu_golem",
            ],
            ClassId::Jishi => vec![
                "pet_xuanjia_turtle",
                "pet_moyu_golem",
                "pet_yunling",
                "pet_jiuwei_fox",
                "pet_cangyuan_chi",
            ],
        }
        .into_iter()
        .map(String::from)
        .collect();

        Self {
            archetype_ids,
            pet_grade,
            speed_tune_support: true,
        }
    }
}

/// Full declarative specification to build one combatant hero + 5-pet roster.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeroLoadoutSpec {
    pub class_id: ClassId,
    pub name: Option<String>,
    pub gear_tier: GearTierPreset,
    pub affix_focus: AffixFocus,
    pub gem_overrides: BTreeMap<EquipSlot, GemKind>,
    pub enlightenment: EnlightenmentPlan,
    pub talent_route: TalentRoutePreset,
    /// Up to 10 tactical artifact IDs (if empty, uses role-curated full 10-slot kit).
    pub artifact_ids: Vec<String>,
    pub artifact_charges: u16,
    pub initial_rage: u16,
    pub pet_roster: PetRosterSpec,
}

impl HeroLoadoutSpec {
    pub fn standard(class_id: ClassId, tier: GearTierPreset) -> Self {
        let affix_focus = match class_id {
            ClassId::Lingxu => AffixFocus::SpeedControl,
            ClassId::Tianjian => AffixFocus::PhysicalBurst,
            ClassId::Xuanlei => AffixFocus::MagicBurst,
            ClassId::Jishi => AffixFocus::TankSustain,
        };
        Self {
            class_id,
            name: None,
            gear_tier: tier,
            affix_focus,
            gem_overrides: BTreeMap::new(),
            enlightenment: EnlightenmentPlan::default_for_class(class_id),
            talent_route: TalentRoutePreset::default_for_class(class_id),
            artifact_ids: default_ten_slot_artifacts(class_id)
                .into_iter()
                .map(String::from)
                .collect(),
            artifact_charges: 15,
            initial_rage: 80,
            pet_roster: PetRosterSpec::default_for_class(class_id, tier.pet_grade()),
        }
    }
}

/// Materialized combatant ready for `BattleEngine`, plus complete audit metadata.
#[derive(Debug, Clone)]
pub struct BuiltHeroLoadout {
    pub unit_init: BattleUnitInit,
    pub equipped: Vec<EquipSnapshot>,
    pub final_stats: CombatStats,
    pub active_resonances: Vec<(EnlightenmentSchool, u8)>,
    pub talent_build: SkillBuild,
    pub equipped_artifact_ids: Vec<String>,
    pub pets: Vec<PetInstance>,
    pub starter_pet_speed_ratio: Option<f32>,
}

/// Canonical 10-slot tactical artifact kits spanning all 24 artifacts across the 4 classes.
pub fn default_ten_slot_artifacts(class_id: ClassId) -> [&'static str; 10] {
    match class_id {
        ClassId::Lingxu => [
            "art_suohun_bell",
            "art_taiqing_vase",
            "art_suxue_cup",
            "art_liangyi_mirror",
            "art_hanyu_pendant",
            "art_chengfeng_seal",
            "art_xuanshuang_seal",
            "art_fuyao_flag",
            "art_zhenyue_seal",
            "art_jinglei_drum",
        ],
        ClassId::Tianjian => [
            "art_pojun_sword",
            "art_guanri_cone",
            "art_chixiao_banner",
            "art_xuanhuang_bell",
            "art_hanyu_pendant",
            "art_cangqiong_drum",
            "art_suiyue_hammer",
            "art_chengfeng_seal",
            "art_fanhun_talisman",
            "art_songfeng_fan",
        ],
        ClassId::Xuanlei => [
            "art_lihuo_lamp",
            "art_liangyi_mirror",
            "art_suxue_cup",
            "art_ganlin_chalice",
            "art_hanyu_pendant",
            "art_xuanshuang_seal",
            "art_zhenyue_seal",
            "art_zhoutian_banner",
            "art_qingdi_lotus",
            "art_fuyao_flag",
        ],
        ClassId::Jishi => [
            "art_taiqing_vase",
            "art_guixu_gourd",
            "art_ganlin_chalice",
            "art_xuanhuang_bell",
            "art_liangyi_mirror",
            "art_qingdi_lotus",
            "art_fanhun_talisman",
            "art_songfeng_fan",
            "art_xuanjia_shield",
            "art_zhoutian_banner",
        ],
    }
}

pub fn default_gem_for_slot(class_id: ClassId, slot: EquipSlot) -> GemKind {
    match slot {
        EquipSlot::Weapon => match class_id {
            ClassId::Tianjian => GemKind::Chiyang,
            ClassId::Xuanlei | ClassId::Jishi | ClassId::Lingxu => GemKind::Xuanling,
        },
        EquipSlot::Helmet => match class_id {
            ClassId::Tianjian => GemKind::Chiyang,
            _ => GemKind::Xuantie,
        },
        EquipSlot::Armor => match class_id {
            ClassId::Xuanlei | ClassId::Jishi => GemKind::Biyu,
            ClassId::Lingxu | ClassId::Tianjian => GemKind::Xuantie,
        },
        EquipSlot::Necklace => match class_id {
            ClassId::Xuanlei | ClassId::Jishi => GemKind::Xuanling,
            _ => GemKind::Biyu,
        },
        EquipSlot::Belt => match class_id {
            ClassId::Lingxu => GemKind::Liufeng,
            _ => GemKind::Changsheng,
        },
        EquipSlot::Boots => GemKind::Liufeng,
    }
}

fn preferred_affix_ids(focus: AffixFocus) -> &'static [&'static str] {
    match focus {
        AffixFocus::Random => &[],
        AffixFocus::SpeedControl => &[
            "affix_spd",
            "affix_seal_hit",
            "affix_hp",
            "affix_seal_resist",
            "affix_pdef",
            "affix_mdef",
        ],
        AffixFocus::PhysicalBurst => &[
            "affix_patk",
            "affix_crit",
            "affix_spd",
            "affix_hp",
            "affix_pdef",
            "affix_seal_resist",
        ],
        AffixFocus::MagicBurst => &[
            "affix_matk",
            "affix_crit",
            "affix_mp",
            "affix_mdef",
            "affix_hp",
            "affix_spd",
        ],
        AffixFocus::TankSustain => &[
            "affix_hp",
            "affix_pdef",
            "affix_mdef",
            "affix_seal_resist",
            "affix_spd",
            "affix_mp",
        ],
    }
}

fn apply_affix_focus(
    data: &GameData,
    grade: Grade,
    focus: AffixFocus,
    rng: &mut DeterministicRng,
) -> Option<Vec<AffixRoll>> {
    let prefs = preferred_affix_ids(focus);
    if prefs.is_empty() {
        return None;
    }
    let count = data.equipment.grade_affix_counts.for_grade(grade) as usize;
    let mut rolls = Vec::with_capacity(count);
    for affix_id in prefs.iter().take(count) {
        if let Some(spec) = data.equipment.affix_pool.iter().find(|a| a.id == *affix_id) {
            let r = spec.ranges.for_grade(grade);
            let value = rng.gen_range_u32(r.min, r.max);
            rolls.push(AffixRoll {
                affix_id: spec.id.clone(),
                value,
            });
        }
    }
    Some(rolls)
}

/// Build a full-mechanics hero + 5-pet roster deterministically from `HeroLoadoutSpec`.
pub fn build_hero_loadout(
    data: &GameData,
    side: BattleSide,
    slot: u8,
    spec: &HeroLoadoutSpec,
    seed: u64,
) -> Result<BuiltHeroLoadout, CoreError> {
    let mut rng = DeterministicRng::new(seed);
    let cls = data
        .class(spec.class_id)
        .ok_or(CoreError::UnknownClass(spec.class_id))?;

    let eq_grade = spec.gear_tier.equip_grade();
    let target_gem_lv = spec.gear_tier.gem_level();
    let enl_grade = spec.gear_tier.enlightenment_grade();

    let mut equipped = Vec::with_capacity(6);
    let mut school_counts: BTreeMap<EnlightenmentSchool, u8> = BTreeMap::new();

    for (idx, eq_slot) in EquipSlot::all().into_iter().enumerate() {
        let item_id = seed
            .wrapping_mul(37)
            .wrapping_add((slot as u64) * 10 + idx as u64 + 1);
        let mut eq = generate_equipment(data, item_id, eq_slot, eq_grade, &mut rng)?;
        eq.equipped = true;

        if let Some(focused_rolls) = apply_affix_focus(data, eq_grade, spec.affix_focus, &mut rng) {
            eq.affixes = focused_rolls;
        }

        // Socket gems up to target level (activating potential cleanly if > 6)
        let gk = spec
            .gem_overrides
            .get(&eq_slot)
            .copied()
            .unwrap_or_else(|| default_gem_for_slot(spec.class_id, eq_slot));
        let mut gem_inv = GemInventory::new();
        for lv in 1..=target_gem_lv {
            gem_inv.add(gk, lv, 1);
        }
        let safe_cap = target_gem_lv.min(data.gems.max_safe_level);
        for lv in 1..=safe_cap {
            socket_gem(data, &mut eq, &mut gem_inv, gk, lv)?;
        }
        if target_gem_lv > data.gems.max_safe_level {
            activate_potential(data, &mut eq, 1, true)?;
            for lv in (data.gems.max_safe_level + 1)..=target_gem_lv {
                socket_gem(data, &mut eq, &mut gem_inv, gk, lv)?;
            }
        }

        // Roll & apply enlightenment according to 2/4/6 plan
        if let Some(school) = spec.enlightenment.school_for_slot(idx) {
            let mut stone_inv = EnlightenmentStoneInventory::new();
            stone_inv.add(school, enl_grade, 1);
            let pending =
                roll_enlightenment_preview(data, &eq, &mut stone_inv, school, enl_grade, &mut rng)?;
            let _ = resolve_enlightenment_preview(&mut eq, pending, true)?;
            *school_counts.entry(school).or_insert(0) += 1;
        }

        equipped.push(eq.to_snapshot());
    }

    let final_stats = compute_character_stats(data, spec.class_id, &equipped)?;

    let mut active_resonances = Vec::new();
    for (school, count) in school_counts {
        for threshold in [2u8, 4, 6] {
            if count >= threshold {
                active_resonances.push((school, threshold));
            }
        }
    }

    // Validate 6-point specialization skill build
    let talent_build =
        SkillBuild::validate_and_create(data, spec.class_id, &spec.talent_route.allocations())?;

    // Compute effective post-talent master speed for pet speed-tuning
    let mut effective_master_spd = final_stats.spd as f32;
    let spd_rank = talent_build.rank("lx_speed_mastery");
    if spd_rank > 0 {
        effective_master_spd *= 1.0 + 0.03 * spd_rank as f32;
    }

    // Equip up to 10 tactical artifacts respecting each artifact's legal grade range
    let mut artifact_loadout = ArtifactLoadout::new();
    let mut equipped_artifact_ids = Vec::new();
    let chosen_artifacts: Vec<String> = if spec.artifact_ids.is_empty() {
        default_ten_slot_artifacts(spec.class_id)
            .into_iter()
            .map(String::from)
            .collect()
    } else {
        spec.artifact_ids.clone()
    };

    for (aidx, aid) in chosen_artifacts.iter().take(10).enumerate() {
        if let Some(adef) = data.artifact(aid) {
            let clamped_grade = eq_grade.clamp(adef.min_grade, adef.max_grade);
            let inst = ArtifactInstance::new(
                data,
                seed.wrapping_mul(53)
                    .wrapping_add((slot as u64) * 100 + aidx as u64 + 1),
                aid,
                clamped_grade,
                spec.artifact_charges.min(data.artifacts.max_charges),
            )?;
            artifact_loadout.equip(data, inst, aidx)?;
            equipped_artifact_ids.push(aid.clone());
        }
    }

    // Build 5-slot summon pet roster with optional legal speed-tuning
    let mut pets = Vec::with_capacity(5);
    for (pidx, aid) in spec.pet_roster.archetype_ids.iter().take(5).enumerate() {
        let pet_id = seed
            .wrapping_mul(71)
            .wrapping_add((slot as u64) * 100 + pidx as u64 + 1);
        let mut pet = generate_pet(data, pet_id, aid, spec.pet_roster.pet_grade, &mut rng)?;

        // Legal speed-tuning: choose the best aptitude within the pet's valid grade range
        if spec.pet_roster.speed_tune_support && aid == "pet_yunling" {
            if let Some(arch) = data.pet(aid) {
                let r = arch.aptitude_ranges.for_grade(spec.pet_roster.pet_grade);
                let target_spd = effective_master_spd * 1.06;
                let mut best_apt = pet.aptitude;
                let mut best_dist = f32::MAX;
                for apt in r.min..=r.max {
                    if let Ok(st) = compute_pet_stats(data, aid, apt as u16) {
                        // With swift_feed (1.20x), prioritize being >= master speed while staying close
                        let feed_spd = st.spd as f32 * 1.20;
                        let dist = if feed_spd >= target_spd {
                            feed_spd - target_spd
                        } else {
                            (target_spd - feed_spd) * 2.5
                        };
                        if dist < best_dist {
                            best_dist = dist;
                            best_apt = apt as u16;
                        }
                    }
                }
                pet.aptitude = best_apt;
            }
        }
        pets.push(pet);
    }

    let starter_pet_speed_ratio = pets.first().and_then(|p| {
        p.compute_stats(data)
            .ok()
            .map(|st| st.spd as f32 / effective_master_spd.max(1.0))
    });

    let display_name = spec
        .name
        .clone()
        .unwrap_or_else(|| format!("{side:?}_{slot}_{}", cls.name));

    let mut unit_init = BattleUnitInit::hero(
        UnitRef { side, slot },
        display_name,
        spec.class_id,
        cls.hero_asset_id.clone(),
        final_stats,
    )
    .with_build(talent_build.clone())
    .with_artifacts(artifact_loadout)
    .with_pet_roster(pets.clone());
    unit_init.initial_rage = spec.initial_rage;

    Ok(BuiltHeroLoadout {
        unit_init,
        equipped,
        final_stats,
        active_resonances,
        talent_build,
        equipped_artifact_ids,
        pets,
        starter_pet_speed_ratio,
    })
}

/// Built-in 5-hero 10v10 team compositions for benchmarking and balance labs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamCompPreset {
    FlexLingxu,
    FlexTianjian,
    FlexXuanlei,
    FlexJishi,
    DoubleBurstPush,
    DoubleControlSustain,
}

impl TeamCompPreset {
    pub const fn classes(self) -> [ClassId; 5] {
        match self {
            Self::FlexLingxu => [
                ClassId::Lingxu,
                ClassId::Tianjian,
                ClassId::Xuanlei,
                ClassId::Jishi,
                ClassId::Lingxu,
            ],
            Self::FlexTianjian => [
                ClassId::Lingxu,
                ClassId::Tianjian,
                ClassId::Xuanlei,
                ClassId::Jishi,
                ClassId::Tianjian,
            ],
            Self::FlexXuanlei => [
                ClassId::Lingxu,
                ClassId::Tianjian,
                ClassId::Xuanlei,
                ClassId::Jishi,
                ClassId::Xuanlei,
            ],
            Self::FlexJishi => [
                ClassId::Lingxu,
                ClassId::Tianjian,
                ClassId::Xuanlei,
                ClassId::Jishi,
                ClassId::Jishi,
            ],
            Self::DoubleBurstPush => [
                ClassId::Lingxu,
                ClassId::Tianjian,
                ClassId::Tianjian,
                ClassId::Xuanlei,
                ClassId::Jishi,
            ],
            Self::DoubleControlSustain => [
                ClassId::Lingxu,
                ClassId::Lingxu,
                ClassId::Xuanlei,
                ClassId::Jishi,
                ClassId::Jishi,
            ],
        }
    }

    pub fn build_team_specs(self, tier: GearTierPreset) -> Vec<HeroLoadoutSpec> {
        let mut specs: Vec<HeroLoadoutSpec> = self
            .classes()
            .into_iter()
            .map(|cid| HeroLoadoutSpec::standard(cid, tier))
            .collect();

        // Diversify duplicate flex slot into alternate specialization branch & starter pet
        if let Some(flex) = specs.get_mut(4) {
            match flex.class_id {
                ClassId::Lingxu => {
                    flex.talent_route = TalentRoutePreset::LxSealMedicineSpeed;
                }
                ClassId::Tianjian => {
                    flex.talent_route = TalentRoutePreset::TjAoeShred;
                }
                ClassId::Xuanlei => {
                    flex.talent_route = TalentRoutePreset::XlSingleBurstCombo;
                }
                ClassId::Jishi => {
                    flex.talent_route = TalentRoutePreset::JsLotusWrathHybrid;
                    flex.enlightenment = EnlightenmentPlan::Split4And2 {
                        major: EnlightenmentSchool::Qinglian,
                        minor: EnlightenmentSchool::Youming,
                    };
                }
            }
        }
        specs
    }
}

/// Inspect a `CombatStats` panel by `StatKind`.
pub const fn stat_value(stats: &CombatStats, kind: StatKind) -> u32 {
    match kind {
        StatKind::Hp => stats.hp,
        StatKind::Mp => stats.mp,
        StatKind::Patk => stats.patk,
        StatKind::Pdef => stats.pdef,
        StatKind::Matk => stats.matk,
        StatKind::Mdef => stats.mdef,
        StatKind::Spd => stats.spd,
        StatKind::CritPct => stats.crit_pct as u32,
        StatKind::SealHitPct => stats.seal_hit_pct as u32,
        StatKind::SealResistPct => stats.seal_resist_pct as u32,
        StatKind::HealPct => stats.heal_pct as u32,
    }
}
