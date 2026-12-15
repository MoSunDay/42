//! End-to-end live server test proving all 7 daily gameplays launch with unique encounter rules,
//! role tags, exit-on-death policies, and execute tailored AI turns over `PvpBattleManager`.

use std::collections::BTreeSet;
use std::time::Duration;
use game_data::{ChallengeStar, ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::Database;
use game_server::net::session::SessionManager;
use game_server::party::PartyManager;
use game_server::pvp::{InteractivePveOpts, PvpBattleManager};
use game_server::world::WorldManager;
use shared_proto::{BattleSide, DeathExitPolicy, TurnCommand};

fn setup_isolated_char(db: &Database, data: &GameData, name: &str) -> u64 {
    let acc_id = AuthCharService::register(db, &format!("acc_{name}"), "pass123456")
        .expect("register");
    let (cid, _) = AuthCharService::create_character(db, data, acc_id, name, ClassId::Tianjian)
        .expect("create char");
    cid
}

#[test]
fn all_seven_daily_modes_launch_distinct_interactive_encounters_and_execute_turns() {
    let db = Database::open_in_memory().expect("isolated in-memory DB");
    let data = GameData::load_embedded().expect("embedded game data");
    let world = WorldManager::new(&data, &db).expect("world");
    let sessions = SessionManager::new(Duration::from_secs(120));
    let parties = PartyManager::new();
    let pvp = PvpBattleManager::new();

    let modes: [(&str, Option<u8>, Vec<String>, bool, &str); 7] = [
        ("star_mansion", None, vec![], false, "主怪"),
        ("hexagram_boss", None, vec![], false, "卦主"),
        ("five_peaks_purge", Some(2), vec![], false, "岳尊"),
        ("taixu_labyrinth", None, vec!["damage_plus_20".into(), "full_start_rage".into()], false, "真身"),
        ("tower_trial", Some(5), vec![], false, "镇塔尊"),
        ("spirit_convoy", None, vec![], true, "劫首"),
        ("dao_sparring", None, vec![], false, "镜像"),
    ];

    let mut summaries = BTreeSet::new();
    let mut role_tag_sets = BTreeSet::new();

    for (idx, (enc, stage_or_floor, blessings, is_convoy, expected_enemy_tag)) in
        modes.iter().enumerate()
    {
        let cid = setup_isolated_char(&db, &data, &format!("daily_hero_{idx}"));
        let (snap, _tier_ev) = pvp
            .start_interactive_pve_with_opts(
                &db,
                &data,
                &world,
                &sessions,
                &parties,
                cid,
                enc,
                Some(ChallengeStar::Star3Ding),
                InteractivePveOpts {
                    stage_or_floor: *stage_or_floor,
                    taixu_blessings: blessings,
                    is_convoy_ambush: *is_convoy,
                },
                20_260,
            )
            .unwrap_or_else(|e| panic!("failed to launch {enc}: {e:?}"));

        let summary = snap
            .encounter_summary
            .clone()
            .unwrap_or_else(|| panic!("{enc} missing encounter_summary"));
        assert!(!summary.is_empty(), "{enc} summary must not be empty");
        assert!(
            summaries.insert(summary.clone()),
            "duplicate encounter_summary for {enc}: {summary}"
        );

        let enemy_tags: Vec<String> = snap
            .units
            .iter()
            .filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet)
            .filter_map(|u| u.role_tag.clone())
            .collect();
        assert!(
            enemy_tags.iter().any(|t| t == expected_enemy_tag),
            "{enc} expected enemy role_tag {expected_enemy_tag}, got {enemy_tags:?}"
        );
        role_tag_sets.insert(enemy_tags.join("|"));

        // Verify ALL summons on field have ExitOnDeath policy!
        for pet in snap.units.iter().filter(|u| u.is_pet) {
            assert_eq!(
                pet.death_policy,
                DeathExitPolicy::ExitOnDeath,
                "all summons in {enc} must be ExitOnDeath"
            );
        }

        // Verify Star Mansion specifically has 1 主怪 + 2 护法 (StayCorpse) + 2 随从 (ExitOnDeath)
        if *enc == "star_mansion" {
            let team_b_heroes: Vec<_> = snap
                .units
                .iter()
                .filter(|u| u.unit_ref.side == BattleSide::TeamB && !u.is_pet)
                .collect();
            assert_eq!(team_b_heroes.len(), 5);
            assert_eq!(team_b_heroes[0].role_tag.as_deref(), Some("主怪"));
            assert_eq!(team_b_heroes[0].death_policy, DeathExitPolicy::StayCorpse);
            assert_eq!(team_b_heroes[1].role_tag.as_deref(), Some("护法"));
            assert_eq!(team_b_heroes[1].death_policy, DeathExitPolicy::StayCorpse);
            assert_eq!(team_b_heroes[2].role_tag.as_deref(), Some("护法"));
            assert_eq!(team_b_heroes[2].death_policy, DeathExitPolicy::StayCorpse);
            assert_eq!(team_b_heroes[3].death_policy, DeathExitPolicy::ExitOnDeath);
            assert_eq!(team_b_heroes[4].death_policy, DeathExitPolicy::ExitOnDeath);
        }

        // Verify Convoy has allied 聚灵宝舟 core on TeamA!
        if *is_convoy {
            assert!(
                snap.units.iter().any(|u| u.unit_ref.side == BattleSide::TeamA && u.role_tag.as_deref() == Some("灵舟")),
                "spirit_convoy must place 灵舟 escort core on TeamA"
            );
        }

        // Execute 1 live turn through PvpBattleManager to confirm tailored AI driver runs cleanly!
        pvp.submit_turn_command(
            &db,
            &data,
            &world,
            &sessions,
            &game_server::pet_realm::PetRealmManager::new(),
            cid,
            snap.battle_id,
            snap.turn,
            TurnCommand::Defend,
            None,
        )
        .unwrap_or_else(|e| panic!("turn submit failed for {enc}: {e:?}"));
    }

    assert_eq!(summaries.len(), 7, "all 7 daily activities must have distinct encounter summaries");
    assert_eq!(role_tag_sets.len(), 7, "all 7 daily activities must have distinct enemy role signatures");
}
