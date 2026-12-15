//! Client verification gate for UnitExitedField removal, MechanicTriggered banner,
//! unit role tags on battle plates, AllyDead pet guard, and 7 daily mechanic summaries.

use std::collections::BTreeSet;
use game_client::AssetCatalog;
use game_client::battle_scene::BattleClientState;
use game_client::ui::battle_plates::format_unit_plate_name;
use game_client::ui::daily_checklist::build_daily_checklist;
use game_client::ui::ui_battle_target::{is_valid_target, PendingTargetKind};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, CharSnapshot,
    CombatStats, DeathExitPolicy, HeroAppearance, ServerMsg, UnitExitReason, UnitRef,
};

fn mk_unit(
    side: BattleSide,
    slot: u8,
    is_pet: bool,
    name: &str,
    role_tag: Option<&str>,
    death_policy: DeathExitPolicy,
    alive: bool,
) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        is_pet,
        name: name.into(),
        class_id: if is_pet { None } else { Some(ClassId::Tianjian) },
        asset_id: if is_pet { "pet_yunling".into() } else { "hero_jianxiake".into() },
        hp: if alive { 1000 } else { 0 },
        max_hp: 1000,
        mp: 500,
        max_mp: 500,
        rage: 30,
        max_rage: 150,
        shield: 0,
        alive,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: FormationPos::default_for_slot(slot),
        party_effect: PartyEffectKind::Balanced,
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None,
        role_tag: role_tag.map(str::to_string),
        linked_group: None,
        death_policy,
    }
}

#[test]
fn client_removes_exited_units_displays_role_tags_and_guards_dead_pet_targeting() {
    let data = GameData::load_embedded().expect("embedded data");
    let hero_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let dead_ally_hero = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let dead_ally_pet = UnitRef { side: BattleSide::TeamA, slot: 5 };
    let boss_ref = UnitRef { side: BattleSide::TeamB, slot: 0 };
    let guard_ref = UnitRef { side: BattleSide::TeamB, slot: 1 };
    let minion_ref = UnitRef { side: BattleSide::TeamB, slot: 3 };

    let snap = BattleSnapshot {
        battle_id: 9001,
        context: BattleContext::PveActivity { activity_id: "star_mansions".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 42,
        units: vec![
            mk_unit(BattleSide::TeamA, 0, false, "玩家剑修", None, DeathExitPolicy::StayCorpse, true),
            mk_unit(BattleSide::TeamA, 1, false, "倒地队友", None, DeathExitPolicy::StayCorpse, false),
            mk_unit(BattleSide::TeamA, 5, true, "倒地灵兽", None, DeathExitPolicy::ExitOnDeath, false),
            mk_unit(BattleSide::TeamB, 0, false, "角木星君", Some("主怪"), DeathExitPolicy::StayCorpse, true),
            mk_unit(BattleSide::TeamB, 1, false, "左护法", Some("护法"), DeathExitPolicy::StayCorpse, true),
            mk_unit(BattleSide::TeamB, 3, false, "星兵", Some("随从"), DeathExitPolicy::ExitOnDeath, true),
        ],
        encounter_summary: Some("【青龙·角木双封阵】三元同陨：主怪与2名护法须同回合同时死亡".into()),
    };

    assert_eq!(format_unit_plate_name(&snap.units[3]), "[主怪]角木星君");
    assert_eq!(format_unit_plate_name(&snap.units[4]), "[护法]左护法");

    let mut client = BattleClientState::new(
        data.clone(),
        AssetCatalog::load_embedded().expect("catalog"),
        hero_ref,
        ClassId::Tianjian,
    );
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));

    assert!(is_valid_target(&client, PendingTargetKind::AllyDead, dead_ally_hero));
    assert!(!is_valid_target(&client, PendingTargetKind::AllyDead, dead_ally_pet));

    let mut after_snap = snap.clone();
    after_snap.units.retain(|u| u.unit_ref != minion_ref && u.unit_ref != dead_ally_pet);
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 9001,
        turn: 1,
        events: vec![
            BattleEvent::UnitDefeated { unit: minion_ref },
            BattleEvent::UnitExitedField { unit: minion_ref, reason: UnitExitReason::Defeated },
            BattleEvent::MechanicTriggered {
                rule_id: "star_guardian_revive_boss".into(),
                banner: "【护法唤主】存活护法引动星力，回合末拉起主怪！".into(),
                affected_units: vec![guard_ref, boss_ref],
            },
        ],
        snapshot: after_snap,
    });
    for _ in 0..80 {
        client.tick(0.10);
    }
    let live_units = &client.snapshot.as_ref().unwrap().units;
    assert!(!live_units.iter().any(|u| u.unit_ref == minion_ref));
    assert!(!live_units.iter().any(|u| u.unit_ref == dead_ally_pet));

    let dummy_char = CharSnapshot {
        char_id: 1,
        name: "测剑".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 6,
        talents: Vec::new(),
        stats: CombatStats {
            hp: 3000, mp: 1000, patk: 800, pdef: 500, matk: 400, mdef: 500, spd: 500,
            crit_pct: 10, seal_hit_pct: 10, seal_resist_pct: 10, heal_pct: 0,
        },
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 0,
        guild_id: None,
        guild_name: None,
        equipment: Vec::new(),
        artifacts: Vec::new(),
        pets: Vec::new(),
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 0,
        pet_skill_books: Vec::new(),
        inventory: Default::default(),
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    };
    let checklist = build_daily_checklist(&data, &dummy_char);
    assert_eq!(checklist.rows.len(), 7);
    let titles: BTreeSet<&str> = checklist.rows.iter().map(|r| r.mechanic_title.as_str()).collect();
    assert_eq!(titles.len(), 7);
}
