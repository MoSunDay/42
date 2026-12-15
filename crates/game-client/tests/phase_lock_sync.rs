//! Frame-accurate (`<= 16ms`) synchronization regression gate for XianMotion TODO 1.2:
//! verifies melee HitFrame alignment, phase-locked 4-stage VFX, Magic Combo Wave-2 VFX,
//! Artifact lifetime & impact shake/hitstop alignment, BlessedRevive flourish, and unified battle clock.

use game_client::battle_scene::MELEE_HIT_FRAME_DELAY_SEC;
use game_client::{AssetCatalog, BattleClientState, FloatingTextKind};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};

fn u(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn make_unit(uref: UnitRef, name: &str, class_id: ClassId, asset: &str, hp: u32) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: uref,
        is_pet: uref.slot >= 5,
        name: name.into(),
        class_id: Some(class_id),
        asset_id: asset.into(),
        hp,
        max_hp: hp,
        mp: 1000,
        max_mp: 1000,
        rage: 150,
        max_rage: 150,
        shield: 0,
        alive: true,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: FormationPos::default_for_slot(uref.slot),
        party_effect: PartyEffectKind::Balanced,
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    }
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

#[test]
fn melee_triple_slash_aligns_hit_frame_and_vfx_impact_within_one_frame() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let hero_a = u(BattleSide::TeamA, 0);
    let hero_b = u(BattleSide::TeamB, 0);
    let snap = BattleSnapshot {
        battle_id: 9101,
        context: BattleContext::PveActivity { activity_id: "sync".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 1,
        units: vec![
            make_unit(hero_a, "天剑少侠", ClassId::Tianjian, "hero_jianxiake", 2600),
            make_unit(hero_b, "敌方剑尊", ClassId::Tianjian, "hero_jianxiake", 3600),
        ],
        encounter_summary: None,
    };
    let mut client = BattleClientState::new(data, catalog, hero_a, ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 9101,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast { actor: hero_a, skill_id: "tianjian_triple_slash".into(), mp_spent: 45 },
            dmg(hero_a, hero_b, 300, false, false),
            dmg(hero_a, hero_b, 360, false, false),
            dmg(hero_a, hero_b, 520, true, false),
        ],
        snapshot: snap,
    });

    let dt = 1.0 / 60.0;
    let mut prev_hp = 3600u32;
    let mut prev_spawned = 0u64;
    let mut hit_count = 0usize;

    for frame in 0..360 {
        client.tick(dt);
        let t = frame as f32 * dt;
        // During Windup+Approach (< 0.78s), ZERO premature Impact VFX may spawn!
        if t < 0.78 {
            assert_eq!(
                client.choreographer.active_phase_counts().impact,
                0,
                "triple slash must NOT spawn Impact VFX prematurely during Windup/Approach at t={t:.3}s"
            );
        }
        let cur_hp = client.unit_snapshot(hero_b).unwrap().hp;
        let cur_spawned = client.choreographer.total_spawned();
        if cur_hp < prev_hp {
            hit_count += 1;
            prev_hp = cur_hp;
            // Exact frame check: Impact VFX spawned on THIS frame!
            assert!(
                cur_spawned > prev_spawned && client.choreographer.active_phase_counts().impact > 0,
                "hit #{hit_count} at t={t:.3}s must spawn Impact VFX on exact damage frame"
            );
            // Exact HitFrame check: attacker escalates attack_combo_1 -> 2 -> 3 within ±1 frame (16.7ms) of 0.250s!
            let ov = client.unit_overrides.get(&hero_a).expect("attacker override active");
            let expected_clip = ["attack_combo_1", "attack_combo_2", "attack_combo_3"][(hit_count - 1).min(2)];
            assert_eq!(ov.anim_name, expected_clip);
            let err = (ov.elapsed_sec - MELEE_HIT_FRAME_DELAY_SEC).abs();
            assert!(
                err <= dt + 0.002,
                "hit #{hit_count} anim HitFrame err={:.1}ms exceeds 1 frame (elapsed={:.3}s, target={:.3}s)",
                err * 1000.0,
                ov.elapsed_sec,
                MELEE_HIT_FRAME_DELAY_SEC
            );
        }
        prev_spawned = cur_spawned;
        if !client.is_playing_events() {
            break;
        }
    }
    assert_eq!(hit_count, 3, "all 3 triple-slash hits must resolve");
}

#[test]
fn aoe_magic_combo_wave2_and_artifact_timing_and_blessed_revive_all_sync() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let a0 = u(BattleSide::TeamA, 0);
    let b0 = u(BattleSide::TeamB, 0);
    let b1 = u(BattleSide::TeamB, 1);
    let snap = BattleSnapshot {
        battle_id: 9102,
        context: BattleContext::PveActivity { activity_id: "sync2".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 2,
        units: vec![
            make_unit(a0, "玄雷法尊", ClassId::Xuanlei, "hero_longtaizi", 2400),
            make_unit(b0, "敌甲", ClassId::Tianjian, "hero_jianxiake", 2500),
            make_unit(b1, "敌乙", ClassId::Jishi, "hero_xuancaie", 2500),
        ],
        encounter_summary: None,
    };
    let mut client = BattleClientState::new(data, catalog, a0, ClassId::Xuanlei);
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 9102,
        turn: 1,
        events: vec![
            // Seq 0: AOE sky thunder with Wave 2 magic combo + BlessedRevive on b0
            BattleEvent::SkillCast { actor: a0, skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 },
            dmg(a0, b0, 2500, false, false),
            BattleEvent::Revived { actor: b0, target: b0, hp_restored: 1200 },
            dmg(a0, b1, 420, false, false),
            dmg(a0, b0, 350, false, true),
            dmg(a0, b1, 350, false, true),
            // Seq 1: Minor artifact must stay aloft through ImpactBeat!
            BattleEvent::ArtifactCast {
                actor: a0,
                artifact_id: "art_suohun_bell".into(),
                rage_spent: 40,
                pvp_charge_consumed: false,
                remaining_charges: 5,
            },
            BattleEvent::RageChanged { target: b0, delta: -70 },
            // Seq 2: Major artifact shake/hitstop must NOT fire at Windup t=0, and MUST fire at Impact!
            BattleEvent::ArtifactCast {
                actor: a0,
                artifact_id: "art_xuanhuang_bell".into(),
                rage_spent: 100,
                pvp_charge_consumed: false,
                remaining_charges: 5,
            },
            BattleEvent::StatusApplied {
                actor: a0,
                target: a0,
                status_key: "phys_dmg_reduce_and_shield".into(),
                turns: 3,
                resisted: false,
            },
        ],
        snapshot: snap,
    });

    let dt = 1.0 / 60.0;
    let mut prev_b1_hp = 2500u32;
    let mut prev_spawned = 0u64;
    let mut b1_hits = 0usize;
    let mut saw_blessed_revive_badge = false;
    let mut saw_minor_art_alive_at_impact = false;
    let mut major_art_hitstop_at_impact = false;
    let mut saw_local_hitstop_with_live_clock = false;

    for _ in 0..900 {
        let clock_before = client.battle_clock_sec();
        let victim_frozen = client.unit_hitstops.is_frozen(b1);
        client.tick(dt);
        if victim_frozen && (client.battle_clock_sec() - clock_before) > 1e-4 {
            saw_local_hitstop_with_live_clock = true;
        }

        // Verify Wave 1 & Wave 2 both spawn Impact VFX on exact HP-drop frame
        let cur_b1_hp = client.unit_snapshot(b1).unwrap().hp;
        let cur_spawned = client.choreographer.total_spawned();
        if cur_b1_hp < prev_b1_hp {
            b1_hits += 1;
            assert!(
                cur_spawned > prev_spawned,
                "AOE hit #{b1_hits} (including Wave-2 magic combo) must spawn Impact VFX on exact damage frame"
            );
            prev_b1_hp = cur_b1_hp;
        }
        prev_spawned = cur_spawned;

        if client
            .floating_texts
            .iter()
            .any(|ft| ft.kind == FloatingTextKind::Revive && ft.text.contains("神佑复生"))
        {
            saw_blessed_revive_badge = true;
        }

        if let Some(dir) = &client.director {
            if dir.active_idx == 1 && dir.seq_elapsed_sec >= 0.90 && dir.seq_elapsed_sec <= 1.05
                && !client.active_artifact_manifestations.is_empty() {
                    saw_minor_art_alive_at_impact = true;
                }
            if dir.active_idx == 2 {
                if dir.seq_elapsed_sec < 0.25 {
                    assert_eq!(
                        client.hitstop_remaining_sec, 0.0,
                        "major artifact must NOT trigger hitstop at Windup t=0"
                    );
                }
                if dir.seq_elapsed_sec >= 0.88 && client.hitstop_remaining_sec > 0.03 {
                    major_art_hitstop_at_impact = true;
                }
            }
        }
        if !client.is_playing_events() {
            break;
        }
    }

    assert_eq!(b1_hits, 2, "Wave 1 + Wave 2 magic combo must both hit b1 with synchronized VFX");
    assert!(saw_blessed_revive_badge, "BlessedRevive must render golden '✦ 神佑复生' badge");
    assert!(saw_minor_art_alive_at_impact, "Minor artifact 3D model must remain aloft at ImpactBeat (t>=0.90s)");
    assert!(major_art_hitstop_at_impact, "Major artifact hitstop must trigger at ImpactBeat, not t=0");
    assert!(
        saw_local_hitstop_with_live_clock,
        "Local hitstop must freeze struck victim while keeping global battle_clock_sec advancing smoothly"
    );
}
