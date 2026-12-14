//! Standalone isolation, deterministic PRNG, and Port/DTO contract smoke tests for `crates/xianlife`.

use game_data::Grade;
use shared_proto::GameErrorCode;
use xianlife::rng::{
    derive_seed, next_u64, roll_bps, roll_index, roll_range_u32, shuffle_deterministic,
    weighted_pick_index,
};
use xianlife::{
    error_code, grade_weight_pairs, is_pvp_battle_kind, life_skill_key, life_skill_title,
    required_profession_for_action, total_grade_weight_bps, BattleKind, BattleVigorEvent,
    CommissionOrder, CommissionStatus, CraftContext, CraftInscription, FiveGradeWeights,
    LifeActionKind, LifeError, LifeProfile, LifeSkillKind, RankBadge, RankBonusProfile,
    VigorState, ALL_LIFE_SKILLS, BPS_SCALE, MAX_RANK_BONUS_BPS_CAP, MIN_RANKED_BONUS_BPS_FLOOR,
    XIANLIFE_CONTRACT_VERSION,
};

#[test]
fn contract_constants_respect_anti_monopoly_bounds() {
    assert_eq!(XIANLIFE_CONTRACT_VERSION, 1);
    assert_eq!(BPS_SCALE, 10_000);
    assert_eq!(MAX_RANK_BONUS_BPS_CAP, 1_500);
    assert_eq!(MIN_RANKED_BONUS_BPS_FLOOR, 400);
    const {
        assert!(MIN_RANKED_BONUS_BPS_FLOOR < MAX_RANK_BONUS_BPS_CAP);
    }
}

#[test]
fn all_four_life_skills_have_unique_keys_and_action_mappings() {
    assert_eq!(ALL_LIFE_SKILLS.len(), 4);
    let keys: Vec<&str> = ALL_LIFE_SKILLS.iter().map(|&k| life_skill_key(k)).collect();
    assert_eq!(
        keys,
        vec!["equip_forge", "alchemy", "artifact_craft", "beast_taming"]
    );
    for skill in ALL_LIFE_SKILLS {
        assert!(!life_skill_title(skill).is_empty());
    }

    assert_eq!(
        required_profession_for_action(LifeActionKind::ForgeEquip),
        LifeSkillKind::EquipForge
    );
    assert_eq!(
        required_profession_for_action(LifeActionKind::BrewMedicine),
        LifeSkillKind::Alchemy
    );
    assert_eq!(
        required_profession_for_action(LifeActionKind::CraftArtifact),
        LifeSkillKind::ArtifactCraft
    );
    assert_eq!(
        required_profession_for_action(LifeActionKind::RefineArtifactEssence),
        LifeSkillKind::ArtifactCraft
    );
    assert_eq!(
        required_profession_for_action(LifeActionKind::TameLearnBook),
        LifeSkillKind::BeastTaming
    );
    assert_eq!(
        required_profession_for_action(LifeActionKind::TameFusePets),
        LifeSkillKind::BeastTaming
    );
}

#[test]
fn pvp_classification_matches_combat_modalities() {
    assert!(is_pvp_battle_kind(BattleKind::GuildWar));
    assert!(is_pvp_battle_kind(BattleKind::SpiritConvoyPvp));
    assert!(is_pvp_battle_kind(BattleKind::PvpWild));

    assert!(!is_pvp_battle_kind(BattleKind::HexagramTrials));
    assert!(!is_pvp_battle_kind(BattleKind::StarMansions));
    assert!(!is_pvp_battle_kind(BattleKind::FivePeaksPurge));
    assert!(!is_pvp_battle_kind(BattleKind::TaixuLabyrinth));
    assert!(!is_pvp_battle_kind(BattleKind::NineHeavensTower));
    assert!(!is_pvp_battle_kind(BattleKind::DaoSparring));
    assert!(!is_pvp_battle_kind(BattleKind::InteractivePve));
    assert!(!is_pvp_battle_kind(BattleKind::PetRealmAmbush));
    assert!(!is_pvp_battle_kind(BattleKind::PetRealmHourlyBoss));
}

#[test]
fn pure_rng_is_bit_deterministic_and_bounds_safe() {
    let s0 = derive_seed(0x42_C0FFEE, 7);
    let (v1, s1) = next_u64(s0);
    let (v1_repeat, s1_repeat) = next_u64(s0);
    assert_eq!((v1, s1), (v1_repeat, s1_repeat));

    let mut cur = s1;
    for _ in 0..256 {
        let (bps, nxt) = roll_bps(cur);
        assert!(bps < BPS_SCALE);
        cur = nxt;
        let (r, nxt2) = roll_range_u32(cur, 10, 20);
        assert!((10..=20).contains(&r));
        cur = nxt2;
        let (idx, nxt3) = roll_index(cur, 5);
        assert!(idx < 5);
        cur = nxt3;
    }

    let items = vec![1u32, 2, 3, 4, 5, 6];
    let (shuf_a, seed_a) = shuffle_deterministic(s0, &items);
    let (shuf_b, seed_b) = shuffle_deterministic(s0, &items);
    assert_eq!(shuf_a, shuf_b);
    assert_eq!(seed_a, seed_b);
    assert_eq!(shuf_a.len(), items.len());

    assert_eq!(weighted_pick_index(s0, &[]), None);
    assert_eq!(weighted_pick_index(s0, &[0, 0, 0]), None);
    let (picked, _) = weighted_pick_index(s0, &[0, 100, 0]).expect("non-zero bucket");
    assert_eq!(picked, 1);
}

#[test]
fn ports_dtos_roundtrip_json_and_error_mapping_is_total() {
    let weights = FiveGradeWeights {
        wu_bps: 2_000,
        ding_bps: 3_500,
        bing_bps: 3_000,
        yi_bps: 1_300,
        jia_bps: 200,
    };
    assert_eq!(total_grade_weight_bps(weights), BPS_SCALE);
    let pairs = grade_weight_pairs(weights);
    assert_eq!(pairs[0], (Grade::Wu, 2_000));
    assert_eq!(pairs[4], (Grade::Jia, 200));

    let ctx = CraftContext {
        crafter_profile: LifeProfile {
            char_id: 1001,
            profession: Some(LifeSkillKind::EquipForge),
            vigor: VigorState {
                current_vigor: 480,
                daily_vigor_gained: 220,
                daily_vigor_day_key: 20261213,
                daily_talisman_used: 1,
                daily_talisman_day_key: 20261213,
            },
            season_score: 3600,
            lifetime_score: 12000,
            total_crafts: 45,
            best_rank: Some(1),
            last_respec_at_ms: None,
            ..LifeProfile::default()
        },
        crafter_name: "剑侠客".to_string(),
        bonus: RankBonusProfile {
            rank: Some(1),
            season_score: 3600,
            bonus_bps: 1500,
            badge: RankBadge::GoldSovereign,
        },
        is_commission: true,
        seed: 99991,
    };
    let encoded = serde_json::to_string(&ctx).expect("serialize CraftContext");
    let decoded: CraftContext = serde_json::from_str(&encoded).expect("deserialize CraftContext");
    assert_eq!(ctx, decoded);

    let event = BattleVigorEvent {
        battle_id: 77,
        char_id: 1001,
        opponent_char_id: Some(1002),
        battle_kind: BattleKind::PvpWild,
        won: true,
        total_turns: 8,
        loser_retreated: false,
        same_opponent_wins_24h: 1,
        current_day_key: 20261213,
    };
    let ev_json = serde_json::to_string(&event).expect("serialize event");
    assert_eq!(
        serde_json::from_str::<BattleVigorEvent>(&ev_json).expect("deserialize event"),
        event
    );

    let order = CommissionOrder {
        commission_id: 5001,
        client_char_id: 2001,
        target_crafter_char_id: Some(1001),
        profession: LifeSkillKind::BeastTaming,
        action: LifeActionKind::TameLearnBook,
        fee_silver: 30_000,
        status: CommissionStatus::Open,
        expires_at_ms: 1_800_000_000_000,
    };
    let ord_json = serde_json::to_string(&order).expect("serialize order");
    assert_eq!(
        serde_json::from_str::<CommissionOrder>(&ord_json).expect("deserialize order"),
        order
    );

    let inscription = CraftInscription {
        crafter_char_id: 1001,
        crafter_name: "剑侠客".to_string(),
        badge: RankBadge::GoldSovereign,
        season_rank: Some(1),
    };
    assert_eq!(inscription.season_rank, Some(1));

    assert_eq!(
        error_code(&LifeError::InsufficientVigor {
            required: 80,
            available: 20
        }),
        GameErrorCode::InsufficientVigor
    );
    assert_eq!(
        error_code(&LifeError::DailyTalismanLimitReached {
            used: 5,
            daily_limit: 5
        }),
        GameErrorCode::DailyTalismanLimitReached
    );
    assert_eq!(
        error_code(&LifeError::ProfessionAlreadyLearned {
            current: "equip_forge".into()
        }),
        GameErrorCode::LifeProfessionAlreadyLearned
    );
}
