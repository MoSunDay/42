//! Pure-functional generator for the 4 challenging 「秘境护灵使团」 guardian NPC formations
//! flanking the hourly guaranteed Bing+ visible summon (明雷) on `L01` (万灵栖境).

use game_core::{
    apply_npc_equipment_bonus, build_wild_pet_unit_init, compute_character_base_stats,
    generate_npc_random_equipment, ArtifactInstance, ArtifactLoadout, BattleUnitInit, CoreError,
    PetInstance, SkillBuild,
};
use game_data::{ClassId, GameData, Grade};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleSide, CombatStats, TalentAllocation, UnitRef};

/// Four distinct themed 「秘境护灵使团」 elite guardian formations matching `pet_realm.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetRealmGuardianFormation {
    /// 青林双封护灵阵：灵虚双封（禁器 + 断药）+ 济世医仙 + 天剑点杀
    AzureWardGuardians,
    /// 雷火压制御兽阵：玄雷双法群压 + 灵虚高速控场 + 济世拉血
    ThunderFlameGuardians,
    /// 百草铁壁守兽阵：双济世（物免护盾 + 群疗净世）+ 天剑破防 + 玄雷收割
    IronBastionGuardians,
    /// 天剑破军守护阵：双天剑爆发点杀 + 灵虚控辅 + 济世保底
    BladeVanguardGuardians,
}

impl PetRealmGuardianFormation {
    pub const ALL: [Self; 4] = [
        Self::AzureWardGuardians,
        Self::ThunderFlameGuardians,
        Self::IronBastionGuardians,
        Self::BladeVanguardGuardians,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::AzureWardGuardians => "azure_ward_guardians",
            Self::ThunderFlameGuardians => "thunder_flame_guardians",
            Self::IronBastionGuardians => "iron_bastion_guardians",
            Self::BladeVanguardGuardians => "blade_vanguard_guardians",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::AzureWardGuardians => "青林双封护灵阵",
            Self::ThunderFlameGuardians => "雷火压制御兽阵",
            Self::IronBastionGuardians => "百草铁壁守兽阵",
            Self::BladeVanguardGuardians => "天剑破军守护阵",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim() {
            "azure_ward_guardians" => Some(Self::AzureWardGuardians),
            "thunder_flame_guardians" => Some(Self::ThunderFlameGuardians),
            "iron_bastion_guardians" => Some(Self::IronBastionGuardians),
            "blade_vanguard_guardians" => Some(Self::BladeVanguardGuardians),
            _ => None,
        }
    }

    /// Deterministically select a configured formation from `pet_realm.toml` using `seed`.
    pub fn select_from_config(data: &GameData, seed: u64) -> Self {
        let configured = &data.pet_realm.hourly_spawn.guardian_formations;
        if configured.is_empty() {
            return Self::ALL[(seed as usize) % Self::ALL.len()];
        }
        let pick = &configured[(seed as usize) % configured.len()];
        Self::from_id(pick).unwrap_or(Self::AzureWardGuardians)
    }
}

/// Complete constructed `TeamB` roster for an hourly Bing+ visible spawn encounter.
#[derive(Debug, Clone)]
pub struct PetRealmHourlyEncounterSpec {
    pub formation: PetRealmGuardianFormation,
    pub units: Vec<BattleUnitInit>,
    pub guardian_count: usize,
    pub escort_pet_count: usize,
    pub wild_pet_slot: UnitRef,
}

#[derive(Debug, Clone, Copy)]
struct GuardianTpl {
    title: &'static str,
    class_id: ClassId,
    asset_id: &'static str,
    mults: [f32; 4], // [hp, atk, def, spd]
    talents: &'static [(&'static str, u8)],
    artifacts: &'static [&'static str],
}

const fn gt(
    title: &'static str,
    class_id: ClassId,
    asset_id: &'static str,
    mults: [f32; 4],
    talents: &'static [(&'static str, u8)],
    artifacts: &'static [&'static str],
) -> GuardianTpl {
    GuardianTpl { title, class_id, asset_id, mults, talents, artifacts }
}

#[derive(Debug, Clone, Copy)]
struct GradeTierProfile {
    equip_grades: &'static [Grade],
    burn_pct: u8,
    equip_scale: f32,
    stat_scale: f32,
    artifact_cap: Grade,
    initial_rage: u16,
}

const fn guardian_tier_profile(wild_grade: Grade) -> GradeTierProfile {
    match wild_grade {
        Grade::Jia => GradeTierProfile {
            equip_grades: &[Grade::Yi, Grade::Jia],
            burn_pct: 28, equip_scale: 0.28, stat_scale: 1.02,
            artifact_cap: Grade::Jia, initial_rage: 46,
        },
        Grade::Yi => GradeTierProfile {
            equip_grades: &[Grade::Bing, Grade::Yi],
            burn_pct: 20, equip_scale: 0.24, stat_scale: 0.97,
            artifact_cap: Grade::Yi, initial_rage: 38,
        },
        _ => GradeTierProfile {
            equip_grades: &[Grade::Ding, Grade::Bing],
            burn_pct: 14, equip_scale: 0.21, stat_scale: 0.92,
            artifact_cap: Grade::Bing, initial_rage: 32,
        },
    }
}

/// Elastic guardian count, escort beast count, and stat scale for `party_size` (`1..=5`).
pub const fn guardian_scaling_for_party(party_size: usize) -> (usize, usize, f32) {
    match party_size {
        0 | 1 => (3, 0, 0.90),
        2 => (3, 0, 0.96),
        3 => (4, 0, 1.00),
        4 => (4, 0, 1.04),
        _ => (4, 1, 1.08),
    }
}

/// Calibrated raid `(hp, atk, def, spd, equip_scale)` multipliers by party size.
const fn party_raid_multipliers(party_size: usize) -> (f32, f32, f32, f32, f32) {
    match party_size {
        0 | 1 => (1.00, 1.00, 1.00, 1.00, 1.00),
        2 => (1.85, 1.42, 1.28, 1.12, 1.75),
        3 => (2.95, 1.88, 1.52, 1.24, 2.55),
        4 => (3.90, 2.16, 1.66, 1.32, 3.15),
        _ => (4.95, 2.42, 1.80, 1.40, 3.75),
    }
}

fn formation_templates(formation: PetRealmGuardianFormation) -> [GuardianTpl; 4] {
    use ClassId::{Jishi, Lingxu, Tianjian, Xuanlei};
    match formation {
        PetRealmGuardianFormation::AzureWardGuardians => [
            gt("青林封器使", Lingxu, "hero_lingxugong", [0.94, 0.86, 0.90, 1.08],
               &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
               &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant", "art_xuanhuang_bell"]),
            gt("青莲护灵医", Jishi, "hero_xuancaie", [1.04, 0.84, 0.96, 0.96],
               &[("js_group_heal", 3), ("js_phys_immune_ward", 2)],
               &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman", "art_xuanhuang_bell"]),
            gt("青锋镇渊剑", Tianjian, "hero_jianxiake_xuanwu", [1.06, 0.96, 0.92, 0.98],
               &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
               &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum"]),
            gt("青林断药使", Lingxu, "hero_lingxugong", [0.92, 0.84, 0.88, 1.05],
               &[("lx_seal_medicine", 2), ("lx_speed_mastery", 3)],
               &["art_suohun_bell", "art_zhenyue_seal", "art_hanyu_pendant"]),
        ],
        PetRealmGuardianFormation::ThunderFlameGuardians => [
            gt("雷火天雷使", Xuanlei, "hero_longtaizi", [0.94, 0.98, 0.88, 0.96],
               &[("xl_aoe_focus", 3), ("xl_combo_surge", 2)],
               &["art_lihuo_lamp", "art_suxue_cup", "art_liangyi_mirror", "art_suohun_bell"]),
            gt("雷火镇风封", Lingxu, "hero_lingxugong", [0.92, 0.86, 0.88, 1.08],
               &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
               &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant"]),
            gt("雷火回春医", Jishi, "hero_xuancaie", [1.02, 0.84, 0.94, 0.95],
               &[("js_group_heal", 3), ("js_single_heal", 2)],
               &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman"]),
            gt("雷火赤焰使", Xuanlei, "hero_longtaizi", [0.92, 0.96, 0.86, 0.94],
               &[("xl_single_burst", 3), ("xl_mana_burn", 2)],
               &["art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup"]),
        ],
        PetRealmGuardianFormation::IronBastionGuardians => [
            gt("百草金钟医", Jishi, "hero_xuancaie", [1.10, 0.84, 1.00, 0.95],
               &[("js_phys_immune_ward", 2), ("js_group_heal", 3)],
               &["art_xuanhuang_bell", "art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman"]),
            gt("百草镇岳剑", Tianjian, "hero_jianxiake_xuanwu", [1.08, 0.94, 0.96, 0.94],
               &[("tj_guard_mastery", 2), ("tj_aoe_focus", 3)],
               &["art_xuanhuang_bell", "art_pojun_sword", "art_guanri_cone"]),
            gt("百草净世医", Jishi, "hero_xuancaie", [1.06, 0.82, 0.98, 0.92],
               &[("js_single_heal", 3), ("js_group_heal", 2)],
               &["art_taiqing_vase", "art_fanhun_talisman", "art_ganlin_chalice"]),
            gt("百草玄盾法", Xuanlei, "hero_longtaizi", [0.98, 0.95, 0.92, 0.93],
               &[("xl_magic_ward", 2), ("xl_aoe_focus", 3)],
               &["art_liangyi_mirror", "art_lihuo_lamp", "art_suxue_cup"]),
        ],
        PetRealmGuardianFormation::BladeVanguardGuardians => [
            gt("破军断空剑", Tianjian, "hero_jianxiake_xuanwu", [1.06, 1.00, 0.92, 1.00],
               &[("tj_single_focus", 3), ("tj_execute_fury", 2)],
               &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum", "art_chixiao_banner"]),
            gt("破军疾影封", Lingxu, "hero_lingxugong", [0.92, 0.86, 0.88, 1.07],
               &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)],
               &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant"]),
            gt("破军续命医", Jishi, "hero_xuancaie", [1.04, 0.84, 0.94, 0.95],
               &[("js_single_heal", 3), ("js_phys_immune_ward", 2)],
               &["art_fanhun_talisman", "art_taiqing_vase", "art_ganlin_chalice"]),
            gt("破军流光剑", Tianjian, "hero_jianxiake_xuanwu", [1.02, 0.98, 0.90, 0.98],
               &[("tj_aoe_focus", 3), ("tj_aoe_shred", 2)],
               &["art_pojun_sword", "art_chixiao_banner", "art_guanri_cone"]),
        ],
    }
}

fn scale_stats(mut s: CombatStats, hp_m: f32, atk_m: f32, def_m: f32, spd_m: f32) -> CombatStats {
    s.hp = ((s.hp as f32) * hp_m).round().max(650.0) as u32;
    s.patk = ((s.patk as f32) * atk_m).round().max(165.0) as u32;
    s.matk = ((s.matk as f32) * atk_m).round().max(165.0) as u32;
    s.pdef = ((s.pdef as f32) * def_m).round().max(135.0) as u32;
    s.mdef = ((s.mdef as f32) * def_m).round().max(135.0) as u32;
    s.spd = ((s.spd as f32) * spd_m).round().max(135.0) as u32;
    s
}

fn build_guardian_artifacts(
    data: &GameData,
    slot: u8,
    ids: &[&str],
    grade_cap: Grade,
) -> ArtifactLoadout {
    let mut loadout = ArtifactLoadout::new();
    for (idx, &aid) in ids.iter().enumerate() {
        let Some(spec) = data.artifact(aid) else { continue };
        let legal_grade = spec.max_grade.min(grade_cap).max(spec.min_grade);
        let uid = 95_000 + u64::from(slot) * 20 + idx as u64;
        if let Ok(inst) = ArtifactInstance::new(data, uid, aid, legal_grade, 8) {
            let _ = loadout.equip_next_free(data, inst);
        }
    }
    loadout
}

/// Pure deterministic constructor for an hourly Bing+ Pet Realm encounter's full `TeamB` roster.
pub fn build_pet_realm_hourly_team_b(
    data: &GameData,
    formation: PetRealmGuardianFormation,
    party_size: usize,
    boss_pet: PetInstance,
    seed: u64,
) -> Result<PetRealmHourlyEncounterSpec, CoreError> {
    let tier = guardian_tier_profile(boss_pet.grade);
    let (guardian_count, escort_pet_count, party_scale) = guardian_scaling_for_party(party_size);
    let (hp_r, atk_r, def_r, spd_r, eq_r) = party_raid_multipliers(party_size);
    let templates = formation_templates(formation);
    let eff_scale = tier.stat_scale * party_scale;
    let mut units = Vec::with_capacity(guardian_count + escort_pet_count + 1);

    for (slot, tpl) in templates.iter().enumerate().take(guardian_count) {
        let base = compute_character_base_stats(data, tpl.class_id)?;
        let unit_seed = seed
            ^ ((slot as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93))
            ^ 0x7711_2233_4455_6688;
        let equip = generate_npc_random_equipment(
            data, unit_seed, tier.equip_grades, tier.burn_pct, tier.equip_scale * eq_r,
        );
        let scaled = apply_npc_equipment_bonus(
            scale_stats(
                base,
                tpl.mults[0] * eff_scale * hp_r,
                tpl.mults[1] * eff_scale * atk_r,
                tpl.mults[2] * eff_scale * def_r,
                tpl.mults[3] * spd_r,
            ),
            &equip.stat_bonus,
        );
        let allocs: Vec<TalentAllocation> = tpl
            .talents
            .iter()
            .map(|(id, rank)| TalentAllocation { talent_id: (*id).to_string(), rank: *rank })
            .collect();
        let build = SkillBuild::validate_and_create(data, tpl.class_id, &allocs)
            .unwrap_or_else(|_| SkillBuild::base_only(tpl.class_id));
        let artifacts = build_guardian_artifacts(data, slot as u8, tpl.artifacts, tier.artifact_cap);

        let mut u = BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamB, slot: slot as u8 },
            tpl.title,
            tpl.class_id,
            tpl.asset_id,
            scaled,
        )
        .with_build(build)
        .with_artifacts(artifacts)
        .with_equipped_appearances(equip.appearances);
        u.initial_rage = tier.initial_rage;
        units.push(u);
    }

    // Slot 5 strictly holds the uniquely capturable Bing+ wild summon (escrowed until victory!)
    let wild_pet_slot = UnitRef { side: BattleSide::TeamB, slot: 5 };
    let boss_unit = build_wild_pet_unit_init(data, wild_pet_slot, boss_pet, true)?;
    units.push(boss_unit);

    // For 5-player parties, add 1 non-capturable escort spirit beast on front-row slot 6
    if escort_pet_count > 0 {
        let escort_base = compute_character_base_stats(data, ClassId::Tianjian)?;
        let escort_stats = scale_stats(
            escort_base,
            0.78 * eff_scale * hp_r,
            0.72 * eff_scale * atk_r,
            0.84 * eff_scale * def_r,
            0.94 * spd_r,
        );
        units.push(BattleUnitInit::pet(
            UnitRef { side: BattleSide::TeamB, slot: 6 },
            "护坛玄甲兽",
            "pet_xuanjia_turtle",
            escort_stats,
        ));
    }

    Ok(PetRealmHourlyEncounterSpec {
        formation,
        units,
        guardian_count,
        escort_pet_count,
        wild_pet_slot,
    })
}
