//! Quantitative timing & zero-overlap tests for `BattleActionDirector` (XianUI TODO #2).

use game_client::battle_scene::{
    compile_turn_choreography, compute_timing_profile, create_director_state,
    director_action_progress, director_effective_duration_sec, director_total_base_duration_sec,
    effective_speed_multiplier, profile_total_sec, step_director, with_speed_preset, ActionPhase,
    DirectorCue, PlaybackSpeedPreset,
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

fn load_data() -> GameData {
    GameData::load_embedded().expect("embedded game data must load")
}

fn single_seq_total(events: &[BattleEvent], data: &GameData) -> (f32, f32) {
    let seqs = compile_turn_choreography(events, data);
    assert_eq!(seqs.len(), 1, "expected 1 compiled sequence, got {}", seqs.len());
    let prof = compute_timing_profile(&seqs[0]);
    (profile_total_sec(&prof), prof.inter_action_beat_sec)
}

#[test]
fn menghuan_shenwu_1x_timing_profiles_hit_exact_target_bands() {
    let data = load_data();
    let a0 = u(BattleSide::TeamA, 0);
    let a1 = u(BattleSide::TeamA, 1);
    let b0 = u(BattleSide::TeamB, 0);

    // 1. TurnBanner: 0.65s
    let (dur, _) = single_seq_total(&[BattleEvent::TurnStarted { turn: 1 }], &data);
    assert!((dur - 0.65).abs() < 0.01, "TurnBanner={dur}");

    // 2. BasicAttack: 1.45~1.65s, inter >= 0.28s
    let (dur, inter) = single_seq_total(&[dmg(a0, b0, 210, false, false)], &data);
    assert!((1.45..=1.65).contains(&dur) && inter >= 0.28, "BasicAttack={dur}, inter={inter}");

    // 3. Single physical skill: 1.80~2.15s
    let (dur, inter) = single_seq_total(
        &[
            BattleEvent::SkillCast { actor: a0, skill_id: "tianjian_pierce_star".into(), mp_spent: 35 },
            dmg(a0, b0, 540, false, false),
        ],
        &data,
    );
    assert!((1.80..=2.15).contains(&dur) && inter >= 0.28, "SinglePhys={dur}");

    // 4. Triple-hit physical skill (剑气三叠): 2.85~3.40s
    let (dur, inter) = single_seq_total(
        &[
            BattleEvent::SkillCast { actor: a0, skill_id: "tianjian_triple_slash".into(), mp_spent: 45 },
            dmg(a0, b0, 320, false, false),
            dmg(a0, b0, 370, false, false),
            dmg(a0, b0, 460, true, false),
            BattleEvent::StatusApplied { actor: a0, target: a0, status_key: "rest".into(), turns: 1, resisted: false },
        ],
        &data,
    );
    assert!((2.85..=3.40).contains(&dur) && inter >= 0.30, "TripleSlash={dur}");

    // 5. Single seal: 1.65~2.05s
    let (dur, inter) = single_seq_total(
        &[
            BattleEvent::SkillCast { actor: a0, skill_id: "lingxu_fengshen_seal".into(), mp_spent: 40 },
            BattleEvent::StatusApplied { actor: a0, target: b0, status_key: "seal_magic".into(), turns: 2, resisted: false },
        ],
        &data,
    );
    assert!((1.65..=2.05).contains(&dur) && inter >= 0.28, "SingleSeal={dur}");

    // 6. 5-target AOE thunder: 2.15~2.65s + magic combo delta ~1.0~1.35s
    let mut aoe_evs = vec![BattleEvent::SkillCast {
        actor: a0,
        skill_id: "xuanlei_sky_thunder".into(),
        mp_spent: 60,
    }];
    for s in 0..5 {
        aoe_evs.push(dmg(a0, u(BattleSide::TeamB, s), 300, false, false));
    }
    let (aoe_dur, inter) = single_seq_total(&aoe_evs, &data);
    assert!((2.15..=2.65).contains(&aoe_dur) && inter >= 0.35, "Aoe5={aoe_dur}");

    for s in 0..3 {
        aoe_evs.push(dmg(a0, u(BattleSide::TeamB, s), 160, false, true));
    }
    let (combo_dur, _) = single_seq_total(&aoe_evs, &data);
    let delta = combo_dur - aoe_dur;
    assert!((0.95..=1.35).contains(&delta), "MagicCombo delta={delta}");

    // 7. Group heal: 1.80~2.25s
    let mut heal_evs = vec![BattleEvent::SkillCast {
        actor: a0,
        skill_id: "jishi_spring_rain".into(),
        mp_spent: 55,
    }];
    for s in 0..4 {
        heal_evs.push(BattleEvent::Healed { actor: a0, target: u(BattleSide::TeamA, s), amount: 420 });
    }
    let (dur, _) = single_seq_total(&heal_evs, &data);
    assert!((1.80..=2.25).contains(&dur), "GroupHeal={dur}");

    // 8. Tactical artifact (PVP charge consumed): 2.20~2.85s
    let (dur, _) = single_seq_total(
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
    assert!((2.20..=2.85).contains(&dur), "Artifact={dur}");

    // 9. Summon / Medicine / Blocked / EndOfTurn burn
    let (dur, _) = single_seq_total(
        &[BattleEvent::PetSummoned {
            owner: a0,
            pet_unit: u(BattleSide::TeamA, 5),
            pet_name: "九尾灵狐".into(),
            summons_used: 1,
        }],
        &data,
    );
    assert!((1.50..=1.80).contains(&dur), "Summon={dur}");

    let (dur, _) = single_seq_total(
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
    assert!((1.25..=1.55).contains(&dur), "Medicine={dur}");

    let (dur, _) = single_seq_total(&[BattleEvent::ActionSkipped { actor: a0, reason: "sealed_magic".into() }], &data);
    assert!((0.85..=1.00).contains(&dur), "Blocked={dur}");

    let (dur, _) = single_seq_total(&[dmg(b0, b0, 110, false, false), BattleEvent::TurnEnded { turn: 2 }], &data);
    assert!((0.85..=1.15).contains(&dur), "EndOfTurnBurn={dur}");
}

#[test]
fn full_10v10_turn_runs_in_16_to_26_seconds_with_strict_zero_overlap_and_zero_event_loss() {
    let data = load_data();
    let a = |slot| u(BattleSide::TeamA, slot);
    let b = |slot| u(BattleSide::TeamB, slot);

    let mut raw = vec![
        BattleEvent::TurnStarted { turn: 3 },
        BattleEvent::SkillCast { actor: a(0), skill_id: "lingxu_fengshen_seal".into(), mp_spent: 40 },
        BattleEvent::StatusApplied { actor: a(0), target: b(0), status_key: "seal_magic".into(), turns: 2, resisted: false },
        BattleEvent::SkillCast { actor: a(1), skill_id: "tianjian_triple_slash".into(), mp_spent: 45 },
        dmg(a(1), b(1), 300, false, false),
        dmg(a(1), b(1), 350, true, false),
        dmg(a(1), b(1), 420, false, false),
        BattleEvent::StatusApplied { actor: a(1), target: a(1), status_key: "rest".into(), turns: 1, resisted: false },
        BattleEvent::SkillCast { actor: a(2), skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 },
    ];
    for s in 0..5 {
        raw.push(dmg(a(2), b(s), 260, false, false));
    }
    raw.extend([
        BattleEvent::SkillCast { actor: a(3), skill_id: "jishi_spring_rain".into(), mp_spent: 55 },
        BattleEvent::Healed { actor: a(3), target: a(0), amount: 380 },
        BattleEvent::Healed { actor: a(3), target: a(1), amount: 380 },
        BattleEvent::Healed { actor: a(3), target: a(2), amount: 380 },
        BattleEvent::ArtifactCast {
            actor: b(2),
            artifact_id: "art_xuanhuang_bell".into(),
            rage_spent: 80,
            pvp_charge_consumed: true,
            remaining_charges: 3,
        },
        BattleEvent::StatusApplied { actor: b(2), target: b(1), status_key: "shield".into(), turns: 2, resisted: false },
        BattleEvent::ActionSkipped { actor: b(0), reason: "sealed_magic".into() },
        BattleEvent::MedicineApplied {
            actor: a(5),
            target: a(1),
            medicine_id: "med_hp_large".into(),
            category: MedicineCategory::HealHp,
            battle_count: 2,
            turn_count: 1,
            reduction_pct: 0,
            effective_value: 750,
            succeeded: true,
        },
        dmg(b(5), a(5), 520, false, false),
        BattleEvent::UnitDefeated { unit: a(5) },
        BattleEvent::PetSummoned { owner: a(4), pet_unit: a(9), pet_name: "苍渊幼螭".into(), summons_used: 2 },
        dmg(b(3), a(2), 240, false, false),
        dmg(b(1), b(1), 95, false, false),
        BattleEvent::TurnEnded { turn: 3 },
    ]);

    let seqs = compile_turn_choreography(&raw, &data);
    let mut state = create_director_state(seqs, PlaybackSpeedPreset::Classic1x);
    let total_1x = director_total_base_duration_sec(&state);
    assert!(
        (16.0..=26.0).contains(&total_1x),
        "10v10 classic 1.0x turn duration should be 16~26s, got {total_1x:.2}s"
    );
    assert_eq!(director_action_progress(&state).1, 10);

    let dt = 1.0 / 60.0;
    let mut active_seq: Option<usize> = None;
    let mut emitted_events: Vec<BattleEvent> = Vec::new();
    let mut sim_elapsed = 0.0f32;
    let mut saw_finished = false;
    let mut saw_inter_beat = 0usize;

    for _ in 0..3000 {
        let (next, cues) = step_director(state, dt, false);
        state = next;
        sim_elapsed += dt;
        for cue in cues {
            match cue {
                DirectorCue::SequenceStarted { seq_index, preamble_events, .. } => {
                    assert!(active_seq.is_none(), "sequence {seq_index} overlapped active {active_seq:?}");
                    active_seq = Some(seq_index);
                    emitted_events.extend(preamble_events);
                }
                DirectorCue::PhaseEntered { phase: ActionPhase::InterActionBeat, .. } => {
                    saw_inter_beat += 1;
                }
                DirectorCue::ImpactBeatTriggered { beat, inline_reactions, .. } => {
                    emitted_events.extend(beat.primary_events);
                    for r in inline_reactions {
                        emitted_events.extend(r.events);
                    }
                }
                DirectorCue::ReactionSubBeatTriggered { reaction, .. } => {
                    emitted_events.extend(reaction.events);
                }
                DirectorCue::SequenceTrailing { trailing_events, .. } => {
                    emitted_events.extend(trailing_events);
                }
                DirectorCue::SequenceCompleted { seq_index } => {
                    assert_eq!(active_seq, Some(seq_index));
                    active_seq = None;
                }
                DirectorCue::TurnPlaybackFinished => {
                    saw_finished = true;
                }
                _ => {}
            }
        }
        if state.finished {
            break;
        }
    }

    assert!(saw_finished && state.finished);
    assert!((sim_elapsed - total_1x).abs() < 0.08, "sim_elapsed={sim_elapsed} vs total={total_1x}");
    assert!(saw_inter_beat >= 10, "every unit action must include an InterActionBeat breath");
    assert_eq!(emitted_events.len(), raw.len(), "director must emit 100% of raw events once");
}

#[test]
fn pve_speed_presets_scale_linearly_while_pvp_locks_to_1x() {
    let data = load_data();
    let raw = vec![
        BattleEvent::SkillCast {
            actor: u(BattleSide::TeamA, 0),
            skill_id: "lingxu_fengshen_seal".into(),
            mp_spent: 40,
        },
        BattleEvent::StatusApplied {
            actor: u(BattleSide::TeamA, 0),
            target: u(BattleSide::TeamB, 0),
            status_key: "seal_magic".into(),
            turns: 2,
            resisted: false,
        },
    ];
    let s1 = create_director_state(compile_turn_choreography(&raw, &data), PlaybackSpeedPreset::Classic1x);
    let base = director_effective_duration_sec(&s1, false);
    let s2 = with_speed_preset(s1.clone(), PlaybackSpeedPreset::Brisk135x);
    let s3 = with_speed_preset(s1, PlaybackSpeedPreset::Swift175x);

    assert!((director_effective_duration_sec(&s2, false) - base / 1.35).abs() < 0.01);
    assert!((director_effective_duration_sec(&s3, false) - base / 1.75).abs() < 0.01);
    assert_eq!(effective_speed_multiplier(PlaybackSpeedPreset::Swift175x, true), 1.0);
    assert!((director_effective_duration_sec(&s3, true) - base).abs() < 0.001);
}
