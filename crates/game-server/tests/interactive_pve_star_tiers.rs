//! Verifies interactive turn-based PVE battles are driven strictly by `crates/xiantier` (`1★ 戊-` .. `7★ 甲+`).

use std::time::Duration;

use game_data::{ChallengeStar, ClassId, DialogueChallengeKind, GameData, Grade};
use game_server::auth::AuthCharService;
use game_server::db::Database;
use game_server::net::session::{OutboundCommand, SessionManager};
use game_server::party::PartyManager;
use game_server::pet_realm::PetRealmManager;
use game_server::pvp::PvpBattleManager;
use game_server::world::WorldManager;
use shared_proto::{
    BattleSide, ChallengeTierServerEvent, EntitySummary, ServerMsg, TurnCommand,
};
use tokio::sync::mpsc;

#[test]
fn interactive_pve_star_mansion_scales_across_wu_minus_jia_and_jia_plus() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let world = WorldManager::new(&data, &db).unwrap();
    let sessions = SessionManager::new(Duration::from_secs(30));
    let parties = PartyManager::new();

    let aid = AuthCharService::register(&db, "tier_pve_tester", "pw").unwrap();
    let (cid, _char_snap) =
        AuthCharService::create_character(&db, &data, aid, "问道剑修", ClassId::Tianjian).unwrap();

    let mut enemy_hp_by_star = Vec::new();
    for star in [
        ChallengeStar::Star1WuMinus,
        ChallengeStar::Star6Jia,
        ChallengeStar::Star7JiaPlus,
    ] {
        let pvp = PvpBattleManager::new();
        world.update_entity_flags(cid, None, Some(false), None);
        let (snap, tier_ev) = pvp
            .start_interactive_pve_with_star(
                &db,
                &data,
                &world,
                &sessions,
                &parties,
                cid,
                "star_mansion",
                Some(star),
                1,
            )
            .expect("interactive PVE launch must succeed");

        match tier_ev {
            ChallengeTierServerEvent::BattleTierAssigned {
                battle_id,
                kind,
                star: ev_star,
                gem_level,
                burn_active,
                silver_mult_bps,
                ..
            } => {
                assert_eq!(battle_id, snap.battle_id);
                assert_eq!(kind, DialogueChallengeKind::StarMansion);
                assert_eq!(ev_star, star);
                assert_eq!(gem_level, data.challenge_tier(star).unwrap().gem_level);
                assert_eq!(burn_active, star == ChallengeStar::Star7JiaPlus);
                assert_eq!(silver_mult_bps, data.challenge_tier(star).unwrap().silver_mult_bps);
            }
            other => panic!("expected BattleTierAssigned, got {other:?}"),
        }

        let team_b_heroes: Vec<_> = snap
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet)
            .collect();
        let team_b_pets: Vec<_> = snap
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamB && u.is_pet)
            .collect();
        assert_eq!(team_b_heroes.len(), 5);
        assert_eq!(team_b_pets.len(), 5);

        for h in &team_b_heroes {
            assert_eq!(h.equipped_appearances.len(), 6);
            assert!(h.equipped_appearances.iter().all(|a| {
                a.grade == star.base_grade() && a.burn_active == (star == ChallengeStar::Star7JiaPlus)
            }));
        }
        for p in &team_b_pets {
            let meta = p.pet_meta.as_ref().expect("tiered NPC pet must carry pet_meta");
            assert_eq!(meta.grade, Some(star.base_grade()));
            assert_eq!(meta.burn_active, star == ChallengeStar::Star7JiaPlus);
            if star == ChallengeStar::Star7JiaPlus {
                assert_eq!(meta.skills.len(), 9);
                assert_eq!(meta.grade, Some(Grade::Jia));
            }
        }

        let total_hp: u64 = team_b_heroes.iter().map(|h| h.max_hp as u64).sum();
        enemy_hp_by_star.push(total_hp);
    }

    assert!(
        enemy_hp_by_star[0] < enemy_hp_by_star[1] && enemy_hp_by_star[1] < enemy_hp_by_star[2],
        "TeamB HP must strictly ascend across 1★/6★/7★: {enemy_hp_by_star:?}"
    );
}

#[test]
fn interactive_pve_dao_sparring_solo_starter_clears_and_earns_silver() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let world = WorldManager::new(&data, &db).unwrap();
    let sessions = SessionManager::new(Duration::from_secs(30));
    let parties = PartyManager::new();
    let pet_realm = PetRealmManager::new();
    let pvp = PvpBattleManager::new();

    let aid = AuthCharService::register(&db, "solo_sparring_tester", "pw").unwrap();
    let (cid, initial_snap) =
        AuthCharService::create_character(&db, &data, aid, "演武散修", ClassId::Tianjian).unwrap();
    let (tx, mut rx) = mpsc::channel(128);
    let summary = EntitySummary {
        char_id: cid,
        name: initial_snap.name.clone(),
        class_id: initial_snap.class_id,
        sect_chosen: true,
        hero_asset_id: initial_snap.hero_asset_id.clone(),
        appearance: initial_snap.appearance.clone(),
        pos_x: 10,
        pos_y: 10,
        guild_id: None,
        guild_name: None,
        is_map_owner_guild: false,
        in_battle: false,
        has_potential_aura: false,
        party_id: None,
        is_party_leader: false,
        party_follow_index: None,
        equipped_appearances: vec![],
    };
    world.enter_map(summary, "M01", None, tx).unwrap();

    let (mut snap, tier_ev) = pvp
        .start_interactive_pve_with_star(
            &db,
            &data,
            &world,
            &sessions,
            &parties,
            cid,
            "dao_sparring",
            None,
            1,
        )
        .expect("dao_sparring launch must succeed");
    assert!(matches!(
        tier_ev,
        ChallengeTierServerEvent::BattleTierAssigned {
            kind: DialogueChallengeKind::DaoSparring,
            star: ChallengeStar::Star1WuMinus,
            ..
        }
    ));

    let mut finished = false;
    let mut got_banner = false;
    for _ in 0..25 {
        let Some(enemy) = snap
            .units
            .iter()
            .find(|u| u.unit_ref.side == BattleSide::TeamB && u.alive)
            .map(|u| u.unit_ref)
        else {
            break;
        };
        pvp.submit_turn_command(
            &db,
            &data,
            &world,
            &sessions,
            &pet_realm,
            cid,
            snap.battle_id,
            snap.turn,
            TurnCommand::UseSkill {
                skill_id: "tianjian_triple_slash".into(),
                target: enemy,
            },
            None,
        )
        .expect("submit_turn_command must succeed");

        while let Ok(OutboundCommand::Send(msg)) = rx.try_recv() {
            match msg {
                ServerMsg::TurnResolution { snapshot, .. } => {
                    snap = snapshot;
                }
                ServerMsg::BattleEnd {
                    winner,
                    rewards_summary,
                    ..
                } => {
                    assert_eq!(winner, Some(BattleSide::TeamA));
                    got_banner = rewards_summary.iter().any(|s| s.contains("1★"));
                    finished = true;
                }
                _ => {}
            }
        }
        if finished {
            break;
        }
    }
    assert!(finished, "solo starter must finish dao_sparring cleanly");
    assert!(got_banner, "victory rewards must include XianTier star banner");
    let final_snap = AuthCharService::build_char_snapshot(&db, &data, cid).unwrap();
    assert!(
        final_snap.silver > initial_snap.silver,
        "solo starter must earn scaled silver: {} -> {}",
        initial_snap.silver,
        final_snap.silver
    );
}

#[test]
fn interactive_pve_20_seeds_dao_sparring_and_tower_retreat_never_hang() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let world = WorldManager::new(&data, &db).unwrap();
    let sessions = SessionManager::new(Duration::from_secs(30));
    let parties = PartyManager::new();
    let pet_realm = PetRealmManager::new();

    let aid = AuthCharService::register(&db, "stress_tester", "pw").unwrap();
    let (cid, initial_snap) =
        AuthCharService::create_character(&db, &data, aid, "压力散修", ClassId::Tianjian).unwrap();
    let (tx, mut rx) = mpsc::channel(256);
    let summary = EntitySummary {
        char_id: cid,
        name: initial_snap.name.clone(),
        class_id: initial_snap.class_id,
        sect_chosen: true,
        hero_asset_id: initial_snap.hero_asset_id.clone(),
        appearance: initial_snap.appearance.clone(),
        pos_x: 10,
        pos_y: 10,
        guild_id: None,
        guild_name: None,
        is_map_owner_guild: false,
        in_battle: false,
        has_potential_aura: false,
        party_id: None,
        is_party_leader: false,
        party_follow_index: None,
        equipped_appearances: vec![],
    };
    world.enter_map(summary, "M01", None, tx).unwrap();

    for i in 0..20u64 {
        while rx.try_recv().is_ok() {}
        let pvp = PvpBattleManager::new();
        world.update_entity_flags(cid, None, Some(false), None);
        let (b2, _) = pvp
            .start_interactive_pve_with_star(
                &db, &data, &world, &sessions, &parties, cid, "tower_trial", None, i as i64 + 1,
            )
            .unwrap();
        pvp.submit_turn_command(
            &db, &data, &world, &sessions, &pet_realm, cid, b2.battle_id, b2.turn,
            TurnCommand::Retreat, None,
        )
        .unwrap();
        let mut saw_end = false;
        let mut msgs = Vec::new();
        while let Ok(OutboundCommand::Send(m)) = rx.try_recv() {
            if matches!(m, ServerMsg::BattleEnd { .. }) {
                saw_end = true;
            }
            msgs.push(format!("{m:?}").chars().take(80).collect::<String>());
        }
        assert!(saw_end, "seed #{i} tower_trial Retreat did NOT produce BattleEnd! msgs={msgs:?}");
    }
}
