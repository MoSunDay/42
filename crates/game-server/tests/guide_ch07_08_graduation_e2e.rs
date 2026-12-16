//! End-to-end Chapters 07 & 08 (问道日常、红名疆域、仙盟周期与 5v5 毕业复盘) + full 28-step
//! graduation verification: real `NineHeavensTowerManager`, real `TaixuLabyrinthManager` 3+ steps,
//! 10-map atlas / Star Mansions & Five Peaks, 50% PVP territory quiz, real `GuildManager::create_guild`,
//! and real 5v5 `drill_graduation_5v5` with `XianArena` AI `GuideCoachReport` + anonymized combat pairs.

use std::time::Duration;

use game_data::{ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::char_sect::{create_wanderer, select_sect_and_sync};
use game_server::daily::DailyQuotaService;
use game_server::db::{now_unix_ms, Database};
use game_server::guide_adapter::{
    ack_tutorial_tip, claim_step_reward_tx, query_guide_snapshot, record_domain_event,
    run_guide_drill, submit_quiz_answer_tx,
};
use game_server::guild::GuildManager;
use game_server::net::session::SessionManager;
use game_server::taixu::{
    TaixuLabyrinthManager, TaixuTileKind, VisibleTile, TAIXU_GRID_SIZE, TAIXU_MAX_STEPS,
};
use game_server::tower_convoy::NineHeavensTowerManager;
use game_server::world::WorldManager;
use shared_proto::{HeroAppearance, TalentAllocation, WireGuideMode};
use xianguide::chapters::{
    build_ch7_ch8_principle_cards, build_seven_dailies_guide, build_seven_day_war_cycle_rules,
    build_territory_map_atlas,
};
use xianguide::GuideDomainEvent;

fn fast_track_through_ch6(db: &Database, data: &GameData, cid: u64, now: i64) {
    let _ = ack_tutorial_tip(db, data, cid, "ch1_01_world_hud", 1000, false, now + 1).unwrap();
    let _ = select_sect_and_sync(db, data, cid, ClassId::Tianjian).unwrap();
    let first_talent_id = data.class(ClassId::Tianjian).unwrap().talents[0].id.clone();
    let _ = AuthCharService::allocate_talents(
        db,
        data,
        cid,
        &[TalentAllocation {
            talent_id: first_talent_id,
            rank: 1,
        }],
    )
    .unwrap();

    let ch1_to_ch6_events = [
        GuideDomainEvent::SectSelected { class_id: "tianjian".into() },
        GuideDomainEvent::TalentsAllocated { points_spent: 1 },
        GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_first_spar".into()), won: true },
        GuideDomainEvent::VigorEarned { delta: 20, total_vigor: 140 },
        GuideDomainEvent::TipAcknowledged { step_id: "ch2_01_vigor_loop".into(), dwell_ms: 1500, hint_opened: false },
        GuideDomainEvent::LifeSkillLearned { profession: "equip_forge".into() },
        GuideDomainEvent::LifeCraftCompleted { profession: "equip_forge".into(), recipe_id: "forge_equip_standard".into() },
        GuideDomainEvent::CommissionInteracted { action: "browse".into() },
        GuideDomainEvent::EquipCrafted { appearance_id: "app_armor_qingyun_robe".into() },
        GuideDomainEvent::EquipIdentified { slot: "armor".into(), grade: "Ding".into() },
        GuideDomainEvent::EquipEquipped { slot: "armor".into() },
        GuideDomainEvent::BoundItemSalvaged,
        GuideDomainEvent::GemSynthed { gem_kind: "xuantie".into(), target_level: 2 },
        GuideDomainEvent::GemSocketed { gem_kind: "xuantie".into(), level: 2 },
        GuideDomainEvent::QuizPassed { quiz_id: "quiz_ch3_potential_jade".into() },
        GuideDomainEvent::EquipEnlightened { school: "yanyang".into() },
        GuideDomainEvent::EquipBurnReviewed,
        GuideDomainEvent::MarketTryOnInspected,
        GuideDomainEvent::EnteredMap { map_id: "L01".into() },
        GuideDomainEvent::WildPetCaptured { map_id: "L01".into(), grade: "Ding".into() },
        GuideDomainEvent::PetWashed,
        GuideDomainEvent::PetBookLearned { skill_id: "p_phys_crit_low".into() },
        GuideDomainEvent::PetFused { result_skill_count: 5 },
        GuideDomainEvent::PetLoadoutSet { slot_idx: 0 },
        GuideDomainEvent::ArtifactEquipped { artifact_id: "art_cangqiong_drum".into(), slot_idx: 2 },
        GuideDomainEvent::ArtifactRecharged { slot_idx: 2, added_charges: 2 },
        GuideDomainEvent::QuizPassed { quiz_id: "quiz_ch5_artifact_charge".into() },
        GuideDomainEvent::BattleArtifactCast { artifact_id: "art_cangqiong_drum".into() },
        GuideDomainEvent::BattleMedicineUsed { category: "heal_hp".into(), same_turn_count: 1 },
        GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_artifact_med".into()), won: true },
        GuideDomainEvent::PartyFormationAdjusted { effect_id: "speed".into() },
        GuideDomainEvent::QuizPassed { quiz_id: "quiz_ch6_formation_tradeoff".into() },
        GuideDomainEvent::BattleMarkSet { mark_id: "focus".into() },
        GuideDomainEvent::BattleCompleted { battle_kind: "dao_sparring".into(), drill_id: Some("drill_formation_marks".into()), won: true },
        GuideDomainEvent::NpcTalked { npc_id: "npc_m01_taishang_elder".into(), talked_today_count: 1 },
        GuideDomainEvent::NpcDialogueEventResolved { npc_id: "npc_m01_taishang_elder".into(), event_kind: "gift_exchange".into(), pk_duel: false },
        GuideDomainEvent::NpcGifted { npc_id: "npc_m01_taishang_elder".into(), new_affinity: 57 },
        GuideDomainEvent::NpcPartyInvited { npc_id: "npc_m01_taishang_elder".into(), accepted: true, affinity: 57 },
        GuideDomainEvent::QuizPassed { quiz_id: "quiz_ch6_npc_bond_rules".into() },
        GuideDomainEvent::TipAcknowledged { step_id: "ch7_00_daily_hub_and_auto_nav".into(), dwell_ms: 1500, hint_opened: true },
    ];
    for (idx, ev) in ch1_to_ch6_events.iter().enumerate() {
        let _ = record_domain_event(db, data, cid, ev, now + 2 + idx as i64).unwrap();
    }

    let claim_ids = [
        "ch1_01_world_hud", "ch1_02_select_sect", "ch1_03_allocate_talents", "ch1_04_first_spar",
        "ch2_01_vigor_loop", "ch2_02_learn_life_skill", "ch2_03_first_craft", "ch2_04_commission_intro",
        "ch3_01_craft_and_identify", "ch3_02_equip_and_bag", "ch3_03_gem_synth_socket",
        "ch3_04_potential_and_jade", "ch3_05_enlightenment_and_burn",
        "ch4_01_enter_pet_realm", "ch4_02_capture_wild_pet", "ch4_03_pet_wash_and_book", "ch4_04_pet_fusion_and_loadout",
        "ch5_01_equip_artifact_dock", "ch5_02_artifact_recharge_rule", "ch5_03_medicine_resistance_drill",
        "ch6_01_party_and_formation", "ch6_02_battle_marks",
        "ch6_03_npc_bond_and_event", "ch6_04_npc_gift_and_party_invite",
        "ch7_00_daily_hub_and_auto_nav",
    ];
    for sid in claim_ids {
        let _ = claim_step_reward_tx(db, data, cid, sid, now + 50).unwrap();
    }
}

#[test]
fn ch07_08_cards_ground_all_7_dailies_5_safe_5_pvp_maps_and_7d_war_cycle() {
    let data = GameData::load_embedded().expect("embedded GameData");

    let dailies = build_seven_dailies_guide(&data);
    assert_eq!(dailies.len(), 7);
    let fail_cost_ids: Vec<&str> = dailies
        .iter()
        .filter(|d| d.failure_consumes_quota)
        .map(|d| d.activity_id.as_str())
        .collect();
    assert_eq!(fail_cost_ids, vec!["taixu_labyrinth", "spirit_convoy"]);
    let pvp_only_ids: Vec<&str> = dailies
        .iter()
        .filter(|d| d.pvp_maps_only)
        .map(|d| d.activity_id.as_str())
        .collect();
    assert_eq!(pvp_only_ids, vec!["hexagram_trials", "spirit_convoy"]);

    let maps = build_territory_map_atlas(&data);
    assert_eq!(maps.len(), 10);
    assert_eq!(maps.iter().filter(|m| !m.is_pvp).count(), 5);
    assert_eq!(maps.iter().filter(|m| m.is_pvp && m.conquerable).count(), 5);

    let war_rules = build_seven_day_war_cycle_rules();
    assert_eq!(war_rules.len(), 4);

    let cards = build_ch7_ch8_principle_cards(&data);
    assert_eq!(cards.len(), 7);
    assert_eq!(cards[0].step_id, "ch7_00_daily_hub_and_auto_nav");
    assert_eq!(cards[1].step_id, "ch7_01_nine_heavens_tower");
    assert_eq!(cards[6].step_id, "ch8_02_graduation_trial");
}

#[test]
fn new_wanderer_completes_ch7_ch8_and_full_31_step_graduation_with_ai_coach_report() {
    let db = Database::open_in_memory().expect("in-memory Turso db");
    let data = GameData::load_embedded().expect("embedded GameData");
    let daily = DailyQuotaService::new();
    let tower = NineHeavensTowerManager::new();
    let taixu = TaixuLabyrinthManager::new();
    let world = WorldManager::new(&data, &db).expect("world manager");
    let sessions = SessionManager::new(Duration::from_secs(60));
    let guilds = GuildManager::new();
    let now = now_unix_ms();

    let acc = AuthCharService::register(&db, "ch78_grad_u1", "secret_pass_123").unwrap();
    let (cid, _) =
        create_wanderer(&db, &data, acc, "问道出师弟子", &HeroAppearance::default()).unwrap();
    fast_track_through_ch6(&db, &data, cid, now);

    let pre = query_guide_snapshot(&db, &data, cid, now + 55).unwrap();
    assert_eq!(
        pre.current_step_id.as_deref(),
        Some("ch7_01_nine_heavens_tower")
    );

    // 1. Step 7.1: Real Nine Heavens Tower Floor 1 clear
    let tower_res = tower
        .challenge_floor(&db, &data, &daily, cid, "M01", 1, Some(true), 70101)
        .expect("clear Nine Heavens Tower floor 1");
    assert!(tower_res.victory && tower_res.floor == 1);
    let out1 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::ActivityProgressed {
            activity_id: "nine_heavens_tower".into(),
            progress_steps: 1,
            won: true,
        },
        now + 56,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out1.newly_completed_steps, vec!["ch7_01_nine_heavens_tower"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch7_01_nine_heavens_tower", now + 57).unwrap();

    // 2. Step 7.2: Real Taixu Labyrinth enter + 3 valid adjacent steps
    let (mut run_view, _) = taixu
        .enter_labyrinth(&db, &data, &daily, cid, "M01", 70201)
        .expect("enter Taixu Labyrinth");
    let mut prev_pos = (run_view.pos_x, run_view.pos_y);
    for _ in 0..3 {
        let (cx, cy) = (run_view.pos_x, run_view.pos_y);
        let candidates = [
            (cx.wrapping_add(1), cy),
            (cx.wrapping_sub(1), cy),
            (cx, cy.wrapping_add(1)),
            (cx, cy.wrapping_sub(1)),
        ];
        let is_walkable = |nx: u8, ny: u8| -> bool {
            let (ix, iy) = (nx as usize, ny as usize);
            if ix >= TAIXU_GRID_SIZE || iy >= TAIXU_GRID_SIZE {
                return false;
            }
            matches!(
                run_view.visible_grid.get(iy * TAIXU_GRID_SIZE + ix),
                Some(VisibleTile::Revealed(kind))
                    if !matches!(kind, TaixuTileKind::Wall | TaixuTileKind::Portal)
            )
        };
        let (nx, ny) = candidates
            .into_iter()
            .find(|&(x, y)| (x, y) != prev_pos && is_walkable(x, y))
            .or_else(|| candidates.into_iter().find(|&(x, y)| is_walkable(x, y)))
            .expect("walkable adjacent Taixu tile");
        prev_pos = (cx, cy);
        let step_out = taixu
            .step_to(&db, &data, cid, nx, ny)
            .expect("step in Taixu Labyrinth");
        run_view = step_out.run_view;
    }
    let steps_taken = u32::from(TAIXU_MAX_STEPS.saturating_sub(run_view.steps_remaining));
    assert!(steps_taken >= 3);
    let out2 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::ActivityProgressed {
            activity_id: "taixu_labyrinth".into(),
            progress_steps: steps_taken,
            won: false,
        },
        now + 58,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out2.newly_completed_steps, vec!["ch7_02_taixu_labyrinth"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch7_02_taixu_labyrinth", now + 59).unwrap();

    // 3. Step 7.3: Star Mansions & Five Peaks 10-map loot atlas walkthrough acknowledgment
    let out3 = ack_tutorial_tip(
        &db,
        &data,
        cid,
        "ch7_03_star_mansions_and_five_peaks",
        2400,
        true,
        now + 60,
    )
    .unwrap();
    assert_eq!(
        out3.newly_completed_steps,
        vec!["ch7_03_star_mansions_and_five_peaks"]
    );
    let _ = claim_step_reward_tx(
        &db,
        &data,
        cid,
        "ch7_03_star_mansions_and_five_peaks",
        now + 61,
    )
    .unwrap();

    // 4. Step 7.4: 50% safe vs PVP territory & convoy/hexagram counterfactual quiz
    let right = submit_quiz_answer_tx(
        &db,
        &data,
        cid,
        "ch7_04_pvp_territory_convoy_hexagram",
        "quiz_ch7_pvp_territory",
        1,
        1600,
        now + 62,
    )
    .unwrap();
    assert!(right.correct);
    assert_eq!(
        right.transition.as_ref().unwrap().newly_completed_steps,
        vec!["ch7_04_pvp_territory_convoy_hexagram"]
    );
    let _ = claim_step_reward_tx(
        &db,
        &data,
        cid,
        "ch7_04_pvp_territory_convoy_hexagram",
        now + 63,
    )
    .unwrap();

    // 5. Step 8.1: Real Guild creation + 7-day World Guild War cycle unlock
    let guild = guilds
        .create_guild(&db, &world, &sessions, cid, "青莲问道盟")
        .expect("create newbie guild");
    let out5 = record_domain_event(
        &db,
        &data,
        cid,
        &GuideDomainEvent::GuildJoinedOrCreated {
            guild_id: guild.guild_id,
        },
        now + 64,
    )
    .unwrap()
    .unwrap();
    assert_eq!(out5.newly_completed_steps, vec!["ch8_01_guild_and_war_cycle"]);
    let _ = claim_step_reward_tx(&db, &data, cid, "ch8_01_guild_and_war_cycle", now + 65).unwrap();

    // 6. Step 8.2: Real 5v5 Graduation Trial (`drill_graduation_5v5`) + XianArena Coach report
    let grad_drill = run_guide_drill(&db, &data, cid, "drill_graduation_5v5", now + 66)
        .expect("run 5v5 graduation trial");
    assert!(grad_drill.won);
    assert!(!grad_drill.coach_summary.turns.is_empty());
    assert!(!grad_drill.coach_summary.summary_zh.is_empty());

    // Verify anonymized combat telemetry pairs persisted to ai_guide_combat_pairs
    let pair_count: i64 = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM ai_guide_combat_pairs WHERE drill_id = 'drill_graduation_5v5'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert!(pair_count >= 1, "graduation trial must archive anonymized combat pairs");

    // Claim final 28th graduation reward -> 28/28 Graduated!
    let _ = claim_step_reward_tx(&db, &data, cid, "ch8_02_graduation_trial", now + 67).unwrap();
    let final_snap = query_guide_snapshot(&db, &data, cid, now + 68).unwrap();
    assert_eq!(final_snap.mode, WireGuideMode::Graduated);
    assert_eq!(final_snap.completed_count, 31);
    assert_eq!(final_snap.claimed_steps.len(), 31);
    assert_eq!(final_snap.total_count, 31);
    assert!(final_snap.graduated_at_ms.is_some());
    assert!(final_snap.current_step_id.is_none());
}
