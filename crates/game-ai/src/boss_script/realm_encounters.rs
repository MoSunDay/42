//! Unified `ChallengeStar`-driven enemy squad builders for:
//! - 太虚秘境 (`taixu_labyrinth`: Ambush Elites & Floor Boss)
//! - 论道演武 (`dao_sparring`: Mirror Sect Masters)
//! - 万灵栖境整点明雷护灵使团 (`pet_realm_hourly_boss`: 4 Guardian Formations, slot 0 reserved for wild Bing+ pet)

use game_core::battle::EncounterRule;
use game_core::{assemble_tiered_npc_unit, BattleUnitInit};
use game_data::{ChallengeStar, ClassId, GameData};
use shared_proto::{BattleSide, DeathExitPolicy, TalentAllocation, UnitRef};
use xiantier::BPS_SCALE;

type RosterEntry<'a> = (ClassId, &'a str, &'a [(&'a str, u8)], &'a [&'a str], &'a str);

/// Build a 太虚秘境 (`taixu_labyrinth`) Ambush Elite (3 units) or Floor Boss (5 units) squad at `star`.
pub fn build_taixu_encounter_with_star(
    data: &GameData,
    is_boss: bool,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let roster: &[RosterEntry<'_>] = if is_boss {
        &[
            (ClassId::Xuanlei, "太虚·星海镇界尊", &[("xl_aoe_focus", 3), ("xl_combo_surge", 2)], &["art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup", "art_suohun_bell", "art_taiqing_vase", "art_xuanhuang_bell"], "pet_jiuwei_fox"),
            (ClassId::Tianjian, "太虚·星刃剑傀", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum", "art_suohun_bell"], "pet_cangyuan_chi"),
            (ClassId::Lingxu, "太虚·幻雾灵使", &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)], &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant"], "pet_yunling"),
            (ClassId::Jishi, "太虚·古仙灵医", &[("js_group_heal", 3), ("js_phys_immune_ward", 2)], &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman"], "pet_xuanjia_turtle"),
            (ClassId::Tianjian, "太虚·守阙剑灵", &[("tj_aoe_focus", 3), ("tj_aoe_shred", 2)], &["art_pojun_sword", "art_chixiao_banner"], "pet_moyu_golem"),
        ]
    } else {
        &[
            (ClassId::Tianjian, "太虚伏兵·剑影", &[("tj_single_focus", 2)], &["art_pojun_sword", "art_guanri_cone"], "pet_cangyuan_chi"),
            (ClassId::Xuanlei, "太虚伏兵·雷灵", &[("xl_aoe_focus", 2)], &["art_lihuo_lamp", "art_suxue_cup"], "pet_jiuwei_fox"),
            (ClassId::Lingxu, "太虚伏兵·迷雾使", &[("lx_speed_mastery", 2)], &["art_hanyu_pendant", "art_chengfeng_seal"], "pet_yunling"),
        ]
    };
    let offset = if is_boss { 10_400 } else { 9_400 };
    assemble_squad(data, roster, star, side, 0, offset, seed ^ 0x7A18_57A2, 91_000)
}

/// Build a 5-hero + 5-pet 论道演武 (`dao_sparring`) mirror master squad at `star`.
pub fn build_dao_sparring_squad_with_star(
    data: &GameData,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let roster: &[RosterEntry<'_>] = &[
        (ClassId::Lingxu, "演武宗师·灵虚", &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)], &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant", "art_liangyi_mirror", "art_taiqing_vase"], "pet_yunling"),
        (ClassId::Tianjian, "演武宗师·天剑", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum", "art_xuanhuang_bell", "art_suohun_bell"], "pet_cangyuan_chi"),
        (ClassId::Xuanlei, "演武宗师·玄雷", &[("xl_aoe_focus", 3), ("xl_combo_surge", 2)], &["art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup", "art_taiqing_vase", "art_suohun_bell"], "pet_jiuwei_fox"),
        (ClassId::Jishi, "演武宗师·济世", &[("js_group_heal", 3), ("js_phys_immune_ward", 2)], &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman", "art_xuanhuang_bell", "art_liangyi_mirror"], "pet_xuanjia_turtle"),
        (ClassId::Tianjian, "演武宗师·破军", &[("tj_aoe_focus", 3), ("tj_aoe_shred", 2)], &["art_pojun_sword", "art_chixiao_banner", "art_xuanhuang_bell", "art_guixu_gourd"], "pet_moyu_golem"),
    ];
    assemble_squad(data, roster, star, side, 0, BPS_SCALE, seed ^ 0xDA05_9A22, 92_000)
}

/// Build the 4-hero + 4-pet 万灵栖境整点明雷护灵使团 (`pet_realm_hourly_boss`) occupying slots `1..=4`
/// (strictly leaving slot `0` free for the guaranteed Bing+ wild capturable summon!).
pub fn build_pet_realm_guardian_squad_with_star(
    data: &GameData,
    formation_id: &str,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> Vec<BattleUnitInit> {
    let roster: &[RosterEntry<'_>] = match formation_id {
        "thunder_flame_guardians" => &[
            (ClassId::Xuanlei, "雷炎护灵·天雷使", &[("xl_aoe_focus", 3), ("xl_combo_surge", 2)], &["art_lihuo_lamp", "art_suxue_cup", "art_liangyi_mirror", "art_suohun_bell"], "pet_jiuwei_fox"),
            (ClassId::Xuanlei, "雷炎护灵·赤焰使", &[("xl_single_burst", 3), ("xl_mana_burn", 2)], &["art_lihuo_lamp", "art_liangyi_mirror", "art_taiqing_vase"], "pet_jiuwei_fox"),
            (ClassId::Lingxu, "雷炎护灵·镇风使", &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)], &["art_suohun_bell", "art_hanyu_pendant", "art_chengfeng_seal"], "pet_yunling"),
            (ClassId::Jishi, "雷炎护灵·回春使", &[("js_group_heal", 3), ("js_single_heal", 2)], &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman"], "pet_xuanjia_turtle"),
        ],
        "iron_bastion_guardians" => &[
            (ClassId::Jishi, "玄壁护灵·金钟医", &[("js_phys_immune_ward", 2), ("js_group_heal", 3)], &["art_xuanhuang_bell", "art_taiqing_vase", "art_ganlin_chalice"], "pet_moyu_golem"),
            (ClassId::Tianjian, "玄壁护灵·镇岳剑", &[("tj_guard_mastery", 2), ("tj_aoe_focus", 3)], &["art_xuanhuang_bell", "art_pojun_sword", "art_guanri_cone"], "pet_moyu_golem"),
            (ClassId::Lingxu, "玄壁护灵·定魂封", &[("lx_seal_medicine", 2), ("lx_speed_mastery", 3)], &["art_suohun_bell", "art_hanyu_pendant", "art_zhenyue_seal"], "pet_xuanjia_turtle"),
            (ClassId::Xuanlei, "玄壁护灵·玄盾法", &[("xl_magic_ward", 2), ("xl_aoe_focus", 3)], &["art_liangyi_mirror", "art_lihuo_lamp", "art_suxue_cup"], "pet_xuanjia_turtle"),
        ],
        "blade_vanguard_guardians" => &[
            (ClassId::Tianjian, "锋芒护灵·断空剑", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum"], "pet_cangyuan_chi"),
            (ClassId::Tianjian, "锋芒护灵·流光剑", &[("tj_aoe_focus", 3), ("tj_aoe_shred", 2)], &["art_pojun_sword", "art_chixiao_banner", "art_guanri_cone"], "pet_cangyuan_chi"),
            (ClassId::Lingxu, "锋芒护灵·疾影封", &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)], &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant"], "pet_yunling"),
            (ClassId::Jishi, "锋芒护灵·续命医", &[("js_single_heal", 3), ("js_phys_immune_ward", 2)], &["art_fanhun_talisman", "art_taiqing_vase", "art_ganlin_chalice"], "pet_xuanjia_turtle"),
        ],
        // Default: `azure_ward_guardians`
        _ => &[
            (ClassId::Lingxu, "青灵护灵·御风使", &[("lx_seal_artifact", 2), ("lx_speed_mastery", 3)], &["art_suohun_bell", "art_chengfeng_seal", "art_hanyu_pendant"], "pet_yunling"),
            (ClassId::Tianjian, "青灵护灵·青锋使", &[("tj_single_focus", 3), ("tj_execute_fury", 2)], &["art_pojun_sword", "art_guanri_cone", "art_cangqiong_drum"], "pet_cangyuan_chi"),
            (ClassId::Xuanlei, "青灵护灵·灵霄使", &[("xl_aoe_focus", 3), ("xl_mana_burn", 2)], &["art_lihuo_lamp", "art_liangyi_mirror", "art_suxue_cup"], "pet_jiuwei_fox"),
            (ClassId::Jishi, "青灵护灵·青莲使", &[("js_group_heal", 3), ("js_phys_immune_ward", 2)], &["art_taiqing_vase", "art_ganlin_chalice", "art_fanhun_talisman"], "pet_xuanjia_turtle"),
        ],
    };
    assemble_squad(data, roster, star, side, 1, BPS_SCALE, seed ^ 0x9E71_B055, 93_000)
}

#[allow(clippy::too_many_arguments)]
fn assemble_squad(
    data: &GameData,
    roster: &[RosterEntry<'_>],
    star: ChallengeStar,
    side: BattleSide,
    slot_start: u8,
    stage_offset_bps: u32,
    seed: u64,
    pet_id_base: u64,
) -> Vec<BattleUnitInit> {
    roster
        .iter()
        .enumerate()
        .map(|(idx, &(cid, name, talents, arts, pet_id))| {
            let allocs: Vec<TalentAllocation> = talents
                .iter()
                .map(|(id, r)| TalentAllocation {
                    talent_id: (*id).to_string(),
                    rank: *r,
                })
                .collect();
            let unit_seed = seed ^ ((idx as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
            let mut u = assemble_tiered_npc_unit(
                data,
                UnitRef {
                    side,
                    slot: slot_start + idx as u8,
                },
                name,
                cid,
                &allocs,
                arts,
                &[(pet_id_base + idx as u64, pet_id)],
                star,
                stage_offset_bps,
                unit_seed,
            )
            .expect("canonical realm encounter unit must assemble cleanly")
            .with_death_policy(DeathExitPolicy::ExitOnDeath);
            crate::npc_smart::strip_wraith_from_npc_pets(&mut u);
            u
        })
        .collect()
}

/// Build the differentiated 太虚秘境 (`taixu_labyrinth`) encounter with real fog-blessing injection
/// and 真身 + 2 太虚幻影 collapse rules (slaying the true body collapses all remaining phantoms!).
#[allow(clippy::too_many_arguments)]
pub fn build_taixu_labyrinth_encounter_with_star(
    data: &GameData,
    is_boss: bool,
    star: ChallengeStar,
    side: BattleSide,
    player_side: BattleSide,
    blessings: &[String],
    seed: u64,
) -> (Vec<BattleUnitInit>, Vec<EncounterRule>, String) {
    let mut units = build_taixu_encounter_with_star(data, is_boss, star, side, seed);
    let mut phantom_slots = Vec::new();
    for (idx, u) in units.iter_mut().enumerate() {
        u.death_policy = DeathExitPolicy::ExitOnDeath;
        match idx {
            0 => {
                u.role_tag = Some("真身".into());
                u.name = if is_boss {
                    "太虚星主·真身".into()
                } else {
                    "秘境灵魅·真身".into()
                };
            }
            1 | 2 => {
                u.role_tag = Some("幻影".into());
                u.name = format!("太虚幻影·{}", if idx == 1 { "左魅" } else { "右魅" });
                u.initial_hp = Some(((u.stats.hp as u64 * 60) / 100).max(1) as u32);
                phantom_slots.push(u.unit_ref.slot);
            }
            _ => {
                u.role_tag = Some("随从".into());
            }
        }
    }
    let rules = vec![EncounterRule::TaixuPhantomLink {
        side,
        true_body_slot: 0,
        phantom_slots,
        player_side,
        blessings: blessings.to_vec(),
    }];
    let blessing_note = if blessings.is_empty() {
        "无祝福入战".to_string()
    } else {
        format!("已激活{}项迷雾祝福", blessings.len())
    };
    let summary = format!(
        "【太虚秘境·斩真破幻】{blessing_note}：斩杀「真身」可令全部「幻影」瞬间坍缩退场；幻影与召唤兽死亡即退场"
    );
    (units, rules, summary)
}
