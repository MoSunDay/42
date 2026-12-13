//! Quantitative MengHuan / ShenWu 1.0x Skill Pacing & 10v10 Zero-Overlap Acceptance Gate (TODO #24).

use game_client::battle_scene::{
    compile_turn_choreography, compute_timing_profile, create_director_state,
    director_effective_duration_sec, director_total_base_duration_sec, effective_speed_multiplier,
    profile_total_sec, step_director, with_speed_preset, ActionPhase, DirectorCue,
    PlaybackSpeedPreset,
};
use game_data::{GameData, MedicineCategory};
use shared_proto::{BattleEvent, BattleSide, UnitRef};

fn u(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn dmg(actor: UnitRef, target: UnitRef, amount: u32, is_crit: bool, is_magic_combo: bool) -> BattleEvent {
    BattleEvent::DamageDealt {
        actor,
        target,
        amount,
        shield_absorbed: 0,
        is_crit,
        is_magic_combo,
        protected_by: None,
    }
}

fn measure_ms(events: &[BattleEvent], data: &GameData) -> (u32, u32) {
    let seqs = compile_turn_choreography(events, data);
    assert_eq!(seqs.len(), 1, "expected 1 compiled sequence");
    let prof = compute_timing_profile(&seqs[0]);
    (
        (profile_total_sec(&prof) * 1000.0).round() as u32,
        (prof.inter_action_beat_sec * 1000.0).round() as u32,
    )
}

#[test]
fn xianui_quant_acceptance_all_10_action_bands_and_10v10_turn_zero_overlap() {
    let data = GameData::load_embedded().expect("embedded game data");
    let a0 = u(BattleSide::TeamA, 0);
    let a1 = u(BattleSide::TeamA, 1);
    let b0 = u(BattleSide::TeamB, 0);

    let (basic_ms, basic_gap) = measure_ms(&[dmg(a0, b0, 220, false, false)], &data);
    assert!((1450..=1650).contains(&basic_ms) && basic_gap >= 280);

    let (single_phys_ms, sp_gap) = measure_ms(
        &[
            BattleEvent::SkillCast { actor: a0, skill_id: "tianjian_pierce_star".into(), mp_spent: 35 },
            dmg(a0, b0, 560, false, false),
        ],
        &data,
    );
    assert!((1800..=2150).contains(&single_phys_ms) && sp_gap >= 280);

    let (triple_ms, tr_gap) = measure_ms(
        &[
            BattleEvent::SkillCast { actor: a0, skill_id: "tianjian_triple_slash".into(), mp_spent: 45 },
            dmg(a0, b0, 310, false, false),
            dmg(a0, b0, 360, false, false),
            dmg(a0, b0, 480, true, false),
            BattleEvent::StatusApplied { actor: a0, target: a0, status_key: "rest".into(), turns: 1, resisted: false },
        ],
        &data,
    );
    assert!((2850..=3400).contains(&triple_ms) && tr_gap >= 280);

    let (seal_ms, seal_gap) = measure_ms(
        &[
            BattleEvent::SkillCast { actor: a0, skill_id: "lingxu_fengshen_seal".into(), mp_spent: 40 },
            BattleEvent::StatusApplied { actor: a0, target: b0, status_key: "seal_magic".into(), turns: 2, resisted: false },
        ],
        &data,
    );
    assert!((1650..=2050).contains(&seal_ms) && seal_gap >= 280);

    let mut aoe5 = vec![BattleEvent::SkillCast { actor: a0, skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 }];
    for s in 0..5 {
        aoe5.push(dmg(a0, u(BattleSide::TeamB, s), 290, false, false));
    }
    let (aoe5_ms, aoe_gap) = measure_ms(&aoe5, &data);
    assert!((2150..=2650).contains(&aoe5_ms) && aoe_gap >= 280);

    let mut heal = vec![BattleEvent::SkillCast { actor: a0, skill_id: "jishi_spring_rain".into(), mp_spent: 55 }];
    for s in 0..4 {
        heal.push(BattleEvent::Healed { actor: a0, target: u(BattleSide::TeamA, s), amount: 420 });
    }
    let (heal_ms, heal_gap) = measure_ms(&heal, &data);
    assert!((1800..=2250).contains(&heal_ms) && heal_gap >= 280);

    let (art_ms, art_gap) = measure_ms(
        &[
            BattleEvent::ArtifactCast {
                actor: a0,
                artifact_id: "art_xuanhuang_bell".into(),
                rage_spent: 80,
                pvp_charge_consumed: true,
                remaining_charges: 4,
            },
            BattleEvent::StatusApplied { actor: a0, target: a1, status_key: "shield".into(), turns: 2, resisted: false },
        ],
        &data,
    );
    assert!((2200..=2850).contains(&art_ms) && art_gap >= 280);

    let (summon_ms, sum_gap) = measure_ms(
        &[BattleEvent::PetSummoned {
            owner: a0,
            pet_unit: u(BattleSide::TeamA, 5),
            pet_name: "青丘灵狐".into(),
            summons_used: 1,
        }],
        &data,
    );
    assert!((1500..=1800).contains(&summon_ms) && sum_gap >= 280);

    let (med_ms, med_gap) = measure_ms(
        &[BattleEvent::MedicineApplied {
            actor: a0,
            target: a1,
            medicine_id: "med_hp_large".into(),
            category: MedicineCategory::HealHp,
            battle_count: 1,
            turn_count: 1,
            reduction_pct: 0,
            effective_value: 800,
            succeeded: true,
        }],
        &data,
    );
    assert!((1250..=1550).contains(&med_ms) && med_gap >= 280);

    let (blocked_ms, _) = measure_ms(&[BattleEvent::ActionSkipped { actor: a0, reason: "sealed_magic".into() }], &data);
    assert!((850..=1000).contains(&blocked_ms));

    // Full 10v10 round simulation at 60fps: assert 16,000~26,000ms and strict 0ms overlap!
    let a = |s| u(BattleSide::TeamA, s);
    let b = |s| u(BattleSide::TeamB, s);
    let mut full = vec![
        BattleEvent::TurnStarted { turn: 2 },
        BattleEvent::SkillCast { actor: a(0), skill_id: "lingxu_fengshen_seal".into(), mp_spent: 40 },
        BattleEvent::StatusApplied { actor: a(0), target: b(0), status_key: "seal_magic".into(), turns: 2, resisted: false },
        BattleEvent::SkillCast { actor: a(1), skill_id: "tianjian_triple_slash".into(), mp_spent: 45 },
        dmg(a(1), b(1), 300, false, false),
        dmg(a(1), b(1), 340, true, false),
        dmg(a(1), b(1), 410, false, false),
        BattleEvent::SkillCast { actor: a(2), skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 },
    ];
    for s in 0..5 {
        full.push(dmg(a(2), b(s), 260, false, false));
    }
    full.extend([
        BattleEvent::SkillCast { actor: a(3), skill_id: "jishi_spring_rain".into(), mp_spent: 55 },
        BattleEvent::Healed { actor: a(3), target: a(0), amount: 380 },
        BattleEvent::Healed { actor: a(3), target: a(1), amount: 380 },
        BattleEvent::ArtifactCast {
            actor: b(2),
            artifact_id: "art_xuanhuang_bell".into(),
            rage_spent: 80,
            pvp_charge_consumed: true,
            remaining_charges: 3,
        },
        BattleEvent::ActionSkipped { actor: b(0), reason: "sealed_magic".into() },
        BattleEvent::MedicineApplied {
            actor: a(5),
            target: a(1),
            medicine_id: "med_hp_large".into(),
            category: MedicineCategory::HealHp,
            battle_count: 1,
            turn_count: 1,
            reduction_pct: 0,
            effective_value: 750,
            succeeded: true,
        },
        dmg(b(5), a(5), 520, false, false),
        BattleEvent::UnitDefeated { unit: a(5) },
        BattleEvent::PetSummoned { owner: a(4), pet_unit: a(9), pet_name: "玉鳞白泽".into(), summons_used: 1 },
        dmg(b(3), a(2), 240, false, false),
        BattleEvent::TurnEnded { turn: 2 },
    ]);

    let mut st = create_director_state(compile_turn_choreography(&full, &data), PlaybackSpeedPreset::Classic1x);
    let round_1x_ms = (director_total_base_duration_sec(&st) * 1000.0).round() as u32;
    let round_135_ms = (director_effective_duration_sec(&with_speed_preset(st.clone(), PlaybackSpeedPreset::Brisk135x), false) * 1000.0).round() as u32;
    let round_175_ms = (director_effective_duration_sec(&with_speed_preset(st.clone(), PlaybackSpeedPreset::Swift175x), false) * 1000.0).round() as u32;
    assert_eq!(effective_speed_multiplier(PlaybackSpeedPreset::Swift175x, true), 1.0);
    assert!((16000..=26000).contains(&round_1x_ms), "10v10 round={round_1x_ms}ms");

    let mut active: Option<usize> = None;
    let mut overlap_ms = 0u32;
    let mut inter_beats = 0usize;
    for _ in 0..3000 {
        let (next, cues) = step_director(st, 1.0 / 60.0, false);
        st = next;
        for c in cues {
            match c {
                DirectorCue::SequenceStarted { seq_index, .. } => {
                    if active.is_some() {
                        overlap_ms += 17;
                    }
                    active = Some(seq_index);
                }
                DirectorCue::SequenceCompleted { .. } => active = None,
                DirectorCue::PhaseEntered { phase: ActionPhase::InterActionBeat, .. } => inter_beats += 1,
                _ => {}
            }
        }
        if st.finished {
            break;
        }
    }
    assert_eq!(overlap_ms, 0, "adjacent actions must have 0ms overlap");
    assert!(inter_beats >= 9);

    println!(
        "XIANUI_PACING_METRICS_JSON={{\"basic_ms\":{basic_ms},\"basic_gap_ms\":{basic_gap},\"single_phys_ms\":{single_phys_ms},\"triple_ms\":{triple_ms},\"seal_ms\":{seal_ms},\"aoe5_ms\":{aoe5_ms},\"heal_ms\":{heal_ms},\"artifact_ms\":{art_ms},\"summon_ms\":{summon_ms},\"medicine_ms\":{med_ms},\"blocked_ms\":{blocked_ms},\"round_10v10_1x_ms\":{round_1x_ms},\"round_10v10_135x_ms\":{round_135_ms},\"round_10v10_175x_ms\":{round_175_ms},\"overlap_ms\":{overlap_ms},\"inter_beats\":{inter_beats}}}"
    );
}
