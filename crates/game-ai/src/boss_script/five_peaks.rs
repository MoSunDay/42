//! 五岳诛邪 (Five Peaks Purge — Stages 1..=5) puzzle encounters powered by `crates/xiantier`.

use game_core::{BattleUnitInit, DeterministicRng};
use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData};
use shared_proto::{BattleSide, DeathExitPolicy};
use xiantier::{stage_offset_bps, BPS_SCALE};

use super::types::{BossActionDirective, BossRule, BossScript, BossTargetPolicy, BossTrigger};
use super::unit_builder::boss_unit_with_star;

/// Legacy entry spawning Five Peaks Purge (`五岳诛邪`) at its canonical default star (`4★ 丙`).
pub fn build_five_peaks_encounter(
    data: &GameData,
    stage: u8,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, BossScript) {
    build_five_peaks_encounter_with_star(data, stage, ChallengeStar::Star4Bing, side, seed)
}

/// Spawn one of the 5 Five Peaks Purge (`五岳诛邪`) puzzle Boss encounters dressed & pet-matched to `star`.
pub fn build_five_peaks_encounter_with_star(
    data: &GameData,
    stage: u8,
    star: ChallengeStar,
    side: BattleSide,
    seed: u64,
) -> (Vec<BattleUnitInit>, BossScript) {
    let mut rng = DeterministicRng::new(seed ^ (stage as u64 * 0x5555));
    let stage_bps = stage_offset_bps(data, DialogueChallengeKind::FivePeaksPurge, stage, 5)
        .unwrap_or(BPS_SCALE);
    let scale = (stage_bps as f32) / (BPS_SCALE as f32);

    let (mut units, script) = match stage.clamp(1, 5) {
        1 => {
            // Stage 1: 东岳泰山 · 玄冰赤焰双煞 (Twin Frost/Flame Revive Puzzle)
            let units = vec![
                boss_unit_with_star(star, data, side, 0, ClassId::Xuanlei, "东岳·玄冰煞", scale * 1.15, &["art_fanhun_talisman"], &[], &mut rng).with_death_policy(DeathExitPolicy::StayCorpse).with_role_tag("双煞").with_linked_group("five_peaks_twins"),
                boss_unit_with_star(star, data, side, 1, ClassId::Tianjian, "东岳·赤焰煞", scale * 1.15, &["art_fanhun_talisman"], &[], &mut rng).with_death_policy(DeathExitPolicy::StayCorpse).with_role_tag("双煞").with_linked_group("five_peaks_twins"),
                boss_unit_with_star(star, data, side, 2, ClassId::Lingxu, "泰山·霜风侍", scale * 0.85, &[], &[], &mut rng),
                boss_unit_with_star(star, data, side, 3, ClassId::Jishi, "泰山·松灵医", scale * 0.85, &[], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_1".into(),
                title: "东岳泰山·玄冰赤焰双煞".into(),
                rules: vec![
                    BossRule {
                        id: "twin_a_died_revive".into(),
                        trigger: BossTrigger::OnAllyDied { watched_slot: 0 },
                        one_shot: false,
                        telegraph_banner: "【双煞共生】赤焰煞感应同源陨落，试图唤起玄冰煞！".into(),
                        directive: BossActionDirective::ReviveTwinIfPartnerAlive {
                            twin_a_slot: 0,
                            twin_b_slot: 1,
                        },
                    },
                    BossRule {
                        id: "twin_b_died_revive".into(),
                        trigger: BossTrigger::OnAllyDied { watched_slot: 1 },
                        one_shot: false,
                        telegraph_banner: "【双煞共生】玄冰煞感应同源陨落，试图唤起赤焰煞！".into(),
                        directive: BossActionDirective::ReviveTwinIfPartnerAlive {
                            twin_a_slot: 0,
                            twin_b_slot: 1,
                        },
                    },
                ],
            };
            (units, script)
        }
        2 => {
            // Stage 2: 西岳华山 · 阴阳剑阵灵尊 (Odd/Even Physical Counter vs Magic Ward Switch)
            let units = vec![
                boss_unit_with_star(star, data, side, 0, ClassId::Tianjian, "西岳·阴阳剑尊", scale * 1.25, &["art_pojun_sword"], &[], &mut rng),
                boss_unit_with_star(star, data, side, 1, ClassId::Tianjian, "华山·青锋卫", scale * 0.90, &[], &[], &mut rng),
                boss_unit_with_star(star, data, side, 2, ClassId::Xuanlei, "华山·紫霞法", scale * 0.90, &[], &[], &mut rng),
                boss_unit_with_star(star, data, side, 3, ClassId::Jishi, "华山·玉泉医", scale * 0.88, &[], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_2".into(),
                title: "西岳华山·阴阳剑阵灵尊".into(),
                rules: vec![
                    BossRule {
                        id: "odd_turn_phys_counter".into(),
                        trigger: BossTrigger::OnOddTurn,
                        one_shot: false,
                        telegraph_banner: "【奇数阳阵】阴阳剑尊开启物理防反姿态，宜用法术集火！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: "counter_stance".into(),
                            turns: 1,
                            value: 25,
                            bonus_rage: 0,
                        },
                    },
                    BossRule {
                        id: "even_turn_magic_ward".into(),
                        trigger: BossTrigger::OnEvenTurn,
                        one_shot: false,
                        telegraph_banner: "【偶数阴阵】阴阳剑尊张开玄光法障，宜用物理破阵！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: "magic_dmg_reduce".into(),
                            turns: 1,
                            value: 40,
                            bonus_rage: 0,
                        },
                    },
                ],
            };
            (units, script)
        }
        3 => {
            // Stage 3: 南岳衡山 · 赤霄祭坛司命 (Altar Rage Charge -> Interruptible via 锁魂镇岳铃!)
            let mut boss = boss_unit_with_star(star, 
                data,
                side,
                0,
                ClassId::Xuanlei,
                "南岳·赤霄司命",
                scale * 1.22,
                &["art_lihuo_lamp"],
                &[],
                &mut rng,
            );
            boss.initial_rage = 60;
            let units = vec![
                boss,
                boss_unit_with_star(star, data, side, 1, ClassId::Lingxu, "衡山·朱火封", scale * 0.90, &[], &[], &mut rng),
                boss_unit_with_star(star, data, side, 2, ClassId::Xuanlei, "衡山·祭坛使", scale * 0.90, &[], &[], &mut rng),
                boss_unit_with_star(star, data, side, 3, ClassId::Jishi, "衡山·丹鼎医", scale * 0.88, &[], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_3".into(),
                title: "南岳衡山·赤霄祭坛司命".into(),
                rules: vec![
                    BossRule {
                        id: "altar_rage_charge".into(),
                        trigger: BossTrigger::OnTurnInterval { every: 2, offset: 1 },
                        one_shot: false,
                        telegraph_banner: "【赤霄祭坛蓄力】司命汲取地火战意 +45，可用锁魂镇岳铃打断！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: String::new(),
                            turns: 0,
                            value: 0,
                            bonus_rage: 45,
                        },
                    },
                    BossRule {
                        id: "altar_rage_burst".into(),
                        trigger: BossTrigger::OnRageThreshold {
                            boss_slot: 0,
                            min_rage: 100,
                        },
                        one_shot: false,
                        telegraph_banner: "【赤霄天罚】祭坛战意盈满，释放离火双曜爆发！".into(),
                        directive: BossActionDirective::ForceArtifact {
                            actor_slot: 0,
                            artifact_slot: 0,
                            target_policy: BossTargetPolicy::LowestHpEnemy,
                        },
                    },
                ],
            };
            (units, script)
        }
        4 => {
            // Stage 4: 北岳恒山 · 玄冥封脉星君 (70% & 40% Phase Shifts + Summon Guardian!)
            let units = vec![
                boss_unit_with_star(star, 
                    data,
                    side,
                    0,
                    ClassId::Lingxu,
                    "北岳·玄冥星君",
                    scale * 1.25,
                    &["art_taiqing_vase"],
                    &["pet_yunling", "pet_moyu_golem", "pet_xuanjia_turtle"],
                    &mut rng,
                ),
                boss_unit_with_star(star, data, side, 1, ClassId::Tianjian, "恒山·寒霜剑", scale * 0.92, &[], &[], &mut rng),
                boss_unit_with_star(star, data, side, 2, ClassId::Xuanlei, "恒山·冰魄法", scale * 0.92, &[], &[], &mut rng),
                boss_unit_with_star(star, data, side, 3, ClassId::Jishi, "恒山·霜华医", scale * 0.90, &[], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_4".into(),
                title: "北岳恒山·玄冥封脉星君".into(),
                rules: vec![
                    BossRule {
                        id: "phase_70_guardian".into(),
                        trigger: BossTrigger::OnHpBelow {
                            boss_slot: 0,
                            pct: 70,
                        },
                        one_shot: true,
                        telegraph_banner: "【玄冥转相·70%】星君召出墨玉护法玄傀！".into(),
                        directive: BossActionDirective::SummonGuardian {
                            owner_slot: 0,
                            loadout_slot: 1,
                        },
                    },
                    BossRule {
                        id: "phase_40_cleanse".into(),
                        trigger: BossTrigger::OnHpBelow {
                            boss_slot: 0,
                            pct: 40,
                        },
                        one_shot: true,
                        telegraph_banner: "【玄冥绝境·40%】星君激活玄霜护道并汲满战意！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: "patk_pdef_up".into(),
                            turns: 3,
                            value: 15,
                            bonus_rage: 60,
                        },
                    },
                ],
            };
            (units, script)
        }
        _ => {
            // Stage 5: 中岳嵩山 · 五岳镇厄魔尊 (Combined 70%/40% Phases + Guardian Summon + Rage Burst)
            let mut boss = boss_unit_with_star(star, 
                data,
                side,
                0,
                ClassId::Tianjian,
                "中岳·五岳镇厄尊",
                scale * 1.30,
                &["art_pojun_sword", "art_xuanhuang_bell"],
                &["pet_cangyuan_chi", "pet_moyu_golem"],
                &mut rng,
            );
            boss.initial_rage = 70;
            let units = vec![
                boss,
                boss_unit_with_star(star, data, side, 1, ClassId::Lingxu, "嵩山·镇魔封", scale * 0.95, &["art_suohun_bell"], &[], &mut rng),
                boss_unit_with_star(star, data, side, 2, ClassId::Xuanlei, "嵩山·岳雷法", scale * 0.95, &[], &[], &mut rng),
                boss_unit_with_star(star, data, side, 3, ClassId::Jishi, "嵩山·灵岳医", scale * 0.95, &["art_ganlin_chalice"], &[], &mut rng),
            ];
            let script = BossScript {
                encounter_id: "five_peaks_stage_5".into(),
                title: "中岳嵩山·五岳镇厄魔尊".into(),
                rules: vec![
                    BossRule {
                        id: "overlord_70_guardian".into(),
                        trigger: BossTrigger::OnHpBelow {
                            boss_slot: 0,
                            pct: 70,
                        },
                        one_shot: true,
                        telegraph_banner: "【五岳震荡·70%】镇厄尊召出墨玉玄傀护法！".into(),
                        directive: BossActionDirective::SummonGuardian {
                            owner_slot: 0,
                            loadout_slot: 1,
                        },
                    },
                    BossRule {
                        id: "overlord_40_aura".into(),
                        trigger: BossTrigger::OnHpBelow {
                            boss_slot: 0,
                            pct: 40,
                        },
                        one_shot: true,
                        telegraph_banner: "【五岳狂怒·40%】镇厄尊战意暴涨，速以锁魂镇岳铃压制！".into(),
                        directive: BossActionDirective::ApplyPhaseAura {
                            actor_slot: 0,
                            status_key: "ally_patk_up".into(),
                            turns: 3,
                            value: 15,
                            bonus_rage: 40,
                        },
                    },
                    BossRule {
                        id: "overlord_rage_burst".into(),
                        trigger: BossTrigger::OnRageThreshold {
                            boss_slot: 0,
                            min_rage: 110,
                        },
                        one_shot: false,
                        telegraph_banner: "【岳裂破军】镇厄尊倾泻破军双锋剑斩杀！".into(),
                        directive: BossActionDirective::ForceArtifact {
                            actor_slot: 0,
                            artifact_slot: 0,
                            target_policy: BossTargetPolicy::LowestHpEnemy,
                        },
                    },
                ],
            };
            (units, script)
        }
    };
    for u in &mut units {
        if u.role_tag.is_none() {
            u.role_tag = Some(if u.unit_ref.slot == 0 { "岳尊" } else { "随从" }.into());
        }
    }
    (units, script)
}

/// Canonical per-stage HUD summary for 五岳诛邪 (`five_peaks_purge`, stages 1..=5).
pub fn five_peaks_stage_summary(stage: u8) -> String {
    match stage.clamp(1, 5) {
        1 => "【五岳第1关·东岳双煞】玄冰煞与赤焰煞共生互拉，须压血同杀；随从与召唤兽死亡即退场".into(),
        2 => "【五岳第2关·西岳剑阵】奇偶回合切换物防反伤与法盾，错峰物法输出；随从与召唤兽死亡即退场".into(),
        3 => "【五岳第3关·南岳业火】业火连灼叠加灼烧，须及时净化回血与控场；随从与召唤兽死亡即退场".into(),
        4 => "【五岳第4关·北岳玄坛】首领周期蓄怒放灭世大招，须削怒/封印打断；随从与召唤兽死亡即退场".into(),
        _ => "【五岳第5关·中岳魔尊】70%血召卫+40%血狂怒双转阶段，控怒集火破魔；随从与召唤兽死亡即退场".into(),
    }
}
