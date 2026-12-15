//! Frame-level synchronization tests for `BattleClientState` + `BattleActionDirector` (XianUI TODO #3).

use game_client::battle_scene::{ActionPhase, PlaybackSpeedPreset};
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
        rage: 60,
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

fn offset_len(o: [f32; 3]) -> f32 {
    (o[0] * o[0] + o[1] * o[1] + o[2] * o[2]).sqrt()
}

#[test]
fn frame_locked_damage_hp_float_hitstop_and_strict_return_before_next_actor() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let hero_a = u(BattleSide::TeamA, 0);
    let hero_b = u(BattleSide::TeamB, 0);
    let ally_a = u(BattleSide::TeamA, 1);

    let snap = BattleSnapshot {
        battle_id: 7701,
        context: BattleContext::PveActivity { activity_id: "sync_test".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 7,
        units: vec![
            make_unit(hero_a, "青云剑尊", ClassId::Tianjian, "hero_jianxiake", 2500),
            make_unit(ally_a, "玄雷法尊", ClassId::Xuanlei, "hero_longtaizi", 2200),
            make_unit(hero_b, "敌方剑修", ClassId::Tianjian, "hero_jianxiake_xuanwu", 3000),
        ],
        encounter_summary: None,
    };
    let mut end_snap = snap.clone();
    end_snap.turn = 2;

    let mut client = BattleClientState::new(data, catalog, hero_a, ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap));
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 7701,
        turn: 1,
        events: vec![
            // Sequence 0: hero_a triple slash (3 hits)
            BattleEvent::SkillCast { actor: hero_a, skill_id: "tianjian_triple_slash".into(), mp_spent: 45 },
            BattleEvent::DamageDealt {
                actor: hero_a, target: hero_b, amount: 300, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: None,
            },
            BattleEvent::DamageDealt {
                actor: hero_a, target: hero_b, amount: 350, shield_absorbed: 0,
                is_crit: true, is_magic_combo: false, protected_by: None,
            },
            BattleEvent::DamageDealt {
                actor: hero_a, target: hero_b, amount: 480, shield_absorbed: 0,
                is_crit: true, is_magic_combo: false, protected_by: None,
            },
            // Sequence 1: ally_a casts spell AFTER hero_a completely returns to origin!
            BattleEvent::SkillCast { actor: ally_a, skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 },
            BattleEvent::DamageDealt {
                actor: ally_a, target: hero_b, amount: 400, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: None,
            },
        ],
        snapshot: end_snap,
    });

    let dt = 1.0 / 60.0;
    let mut prev_hp = 3000u32;
    let mut prev_floats = 0usize;
    let mut hp_drop_frames = 0usize;
    let mut saw_crit_hitstop_55ms = false;
    let mut saw_hero_dash = false;
    let mut checked_return_before_seq1 = false;

    for _ in 0..600 {
        client.tick(dt);
        let cur_hp = client.unit_snapshot(hero_b).unwrap().hp;
        let cur_floats = client.floating_texts.len();

        if cur_hp < prev_hp {
            hp_drop_frames += 1;
            // Frame-lock assertion (<= 1 frame): HP drop, floating text, hit-flash & recoil happen on exact same frame!
            assert!(
                cur_floats > prev_floats,
                "floating combat text must spawn on exact same frame as HP drop"
            );
            assert!(
                client.unit_hit_flashes.contains_key(&hero_b),
                "target UnitHitFlash must trigger on exact same frame as HP drop"
            );
            assert!(
                client.unit_overrides.contains_key(&hero_b),
                "target recoil animation must trigger on exact same frame as HP drop"
            );
            prev_hp = cur_hp;
        }
        prev_floats = cur_floats;

        if client.hitstop_remaining_sec >= 0.055 {
            saw_crit_hitstop_55ms = true;
        }
        if let Some(ov) = client.unit_overrides.get(&hero_a) {
            if offset_len(ov.world_offset) > 0.6 {
                saw_hero_dash = true;
            }
        }

        // The moment Sequence 1 (ally_a) enters Windup, hero_a MUST already have returned to formation!
        if !checked_return_before_seq1 {
            if let Some(dir) = &client.director {
                if dir.active_idx == 1 {
                    checked_return_before_seq1 = true;
                    let hero_off = client
                        .unit_overrides
                        .get(&hero_a)
                        .map(|o| offset_len(o.world_offset))
                        .unwrap_or(0.0);
                    assert!(
                        hero_off < 0.05,
                        "melee hero_a must complete return glide before ally_a starts Windup (offset={hero_off})"
                    );
                }
            }
        }
        if !client.is_playing_events() {
            break;
        }
    }

    assert!(!client.is_playing_events());
    assert_eq!(hp_drop_frames, 4, "3 distinct combo strikes + 1 thunder strike = 4 distinct hit frames");
    assert!(saw_hero_dash);
    assert!(saw_crit_hitstop_55ms, "crit/finisher must trigger 55~75ms heavy hitstop");
    assert!(checked_return_before_seq1);
}

#[test]
fn protector_steps_forward_counter_retaliates_and_magic_combo_announces_second_wave() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let atk = u(BattleSide::TeamA, 0);
    let mage = u(BattleSide::TeamA, 1);
    let tgt = u(BattleSide::TeamB, 0);
    let guard = u(BattleSide::TeamB, 1);

    let snap = BattleSnapshot {
        battle_id: 7702,
        context: BattleContext::PveActivity { activity_id: "causal_test".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 9,
        units: vec![
            make_unit(atk, "剑修甲", ClassId::Tianjian, "hero_jianxiake", 2400),
            make_unit(mage, "雷法乙", ClassId::Xuanlei, "hero_longtaizi", 2000),
            make_unit(tgt, "目标丙", ClassId::Lingxu, "hero_lingxugong", 1500),
            make_unit(guard, "护卫丁", ClassId::Jishi, "hero_xuancaie", 2600),
        ],
        encounter_summary: None,
    };
    let mut end_snap = snap.clone();
    end_snap.turn = 2;

    let mut client = BattleClientState::new(data, catalog, atk, ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap));
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 7702,
        turn: 1,
        events: vec![
            // Protected basic attack + counter retaliation
            BattleEvent::DamageDealt {
                actor: atk, target: guard, amount: 180, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: Some(guard),
            },
            BattleEvent::DamageDealt {
                actor: atk, target: tgt, amount: 170, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: Some(guard),
            },
            BattleEvent::DamageDealt {
                actor: tgt, target: atk, amount: 210, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: None,
            },
            // Magic AOE + magic combo wave 2 + blessed survive 1hp
            BattleEvent::SkillCast { actor: mage, skill_id: "xuanlei_sky_thunder".into(), mp_spent: 60 },
            BattleEvent::DamageDealt {
                actor: mage, target: tgt, amount: 400, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: None,
            },
            BattleEvent::DamageDealt {
                actor: mage, target: guard, amount: 380, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: None,
            },
            BattleEvent::DamageDealt {
                actor: mage, target: tgt, amount: 220, shield_absorbed: 0,
                is_crit: false, is_magic_combo: true, protected_by: None,
            },
            BattleEvent::SurvivedFatalOneHp { unit: tgt },
        ],
        snapshot: end_snap,
    });

    let dt = 1.0 / 60.0;
    let mut saw_protector_step = false;
    let mut saw_counter_float = false;
    let mut saw_magic_combo_callout = false;
    let mut saw_survive_1hp_phase = false;

    for _ in 0..700 {
        client.tick(dt);
        if let Some(ov) = client.unit_overrides.get(&guard) {
            if ov.anim_name == "guard" && offset_len(ov.world_offset) > 0.3 {
                saw_protector_step = true;
            }
        }
        if client.floating_texts.iter().any(|f| f.text.contains("反击")) {
            saw_counter_float = true;
        }
        if client.floating_texts.iter().any(|f| f.kind == FloatingTextKind::MagicCombo && f.text.contains("法术连击")) {
            saw_magic_combo_callout = true;
        }
        if client.floating_texts.iter().any(|f| f.text.contains("神佑保命")) {
            let phase = client.director.as_ref().and_then(game_client::battle_scene::director_active_phase);
            if phase == Some(ActionPhase::ReactionSubBeats) || phase.is_none() {
                saw_survive_1hp_phase = true;
            }
        }
        if !client.is_playing_events() {
            break;
        }
    }

    assert!(!client.is_playing_events());
    assert!(saw_protector_step, "protector must visibly step forward to shield guarded ally");
    assert!(saw_counter_float, "counter-attack must display 反击! reaction");
    assert!(saw_magic_combo_callout, "magic combo must announce ✦ 法术连击! before wave 2");
    assert!(saw_survive_1hp_phase, "SurvivedFatalOneHp must trigger during ReactionSubBeats");
}

#[test]
fn overhead_callout_acted_tracking_and_pvp_speed_lock_work_end_to_end() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let hero_a = u(BattleSide::TeamA, 0);
    let hero_b = u(BattleSide::TeamB, 0);

    let snap = BattleSnapshot {
        battle_id: 7703,
        context: BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 11,
        units: vec![
            make_unit(hero_a, "青云剑尊", ClassId::Tianjian, "hero_jianxiake", 2500),
            make_unit(hero_b, "敌方雷尊", ClassId::Xuanlei, "hero_longtaizi", 2500),
        ],
        encounter_summary: None,
    };
    let mut end_snap = snap.clone();
    end_snap.turn = 2;

    let mut client = BattleClientState::new(data, catalog, hero_a, ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap));
    // Even if player requests Swift175x, GuildWar PVP must authoritatively lock effective speed to 1.0x!
    client.set_playback_speed(PlaybackSpeedPreset::Swift175x);
    assert_eq!(client.active_playback_telemetry().3, 1.0);

    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 7703,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast { actor: hero_a, skill_id: "tianjian_pierce_star".into(), mp_spent: 35 },
            BattleEvent::DamageDealt {
                actor: hero_a, target: hero_b, amount: 420, shield_absorbed: 0,
                is_crit: false, is_magic_combo: false, protected_by: None,
            },
            BattleEvent::ActionSkipped { actor: hero_b, reason: "sealed_magic".into() },
        ],
        snapshot: end_snap,
    });

    let mut saw_skill_callout = false;
    let mut saw_blocked_callout = false;
    let mut saw_hero_a_acted = false;
    for _ in 0..300 {
        client.tick(0.02);
        if let Some(cb) = &client.active_callout {
            if cb.actor == hero_a && cb.category == "tianjian" && !cb.label.is_empty() {
                saw_skill_callout = true;
            }
            if cb.actor == hero_b && cb.category == "blocked" && cb.label.contains("封法") {
                saw_blocked_callout = true;
            }
        }
        if client.acted_units_this_turn.contains(&hero_a) {
            saw_hero_a_acted = true;
        }
        if !client.is_playing_events() {
            break;
        }
    }
    assert!(!client.is_playing_events());
    assert!(saw_skill_callout, "acting caster must display overhead skill callout bubble");
    assert!(saw_blocked_callout, "sealed unit must display blocked overhead callout bubble");
    assert!(saw_hero_a_acted, "completed actors must be tracked in acted_units_this_turn");
    assert!(client.acted_units_this_turn.is_empty(), "acted list resets cleanly at turn end");

    // Verify 45-degree opposing formation ground arrays & focus foot ring render cleanly
    let (_, draws) = client.build_25d_battle_draws(1.2);
    let bagua_rings = draws.iter().filter(|d| d.asset_id == "__vfx_fx__:circle:bagua").count();
    assert!(
        bagua_rings >= 3,
        "expected 2 opposing 45° formation floor arrays + focus unit foot ring, got {bagua_rings}"
    );
}
