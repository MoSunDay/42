//! Binary Wire Frame v1/v2 roundtrip, idempotency classification, CLI error mapping,
//! and schema fingerprint tests for XianLife protocol messages.

use game_data::Grade;
use shared_proto::{
    decode_frame, encode_frame, map_game_error_for_cli, requires_idempotency, ClientMsg,
    DesensitizedErrorKind, GameErrorCode, LifeCommand, LifeCommissionPayload, LifeCommissionView,
    LifeCraftInscriptionView, LifeLeaderboardView, LifeProfileView, LifeRankEntryView,
    LifeServerEvent, ServerMsg, WireCommissionStatus, WireLifeActionKind, WireLifeRankBadge,
    WireLifeSkillKind, PROTOCOL_SCHEMA_SOURCES,
};

#[test]
fn schema_hash_includes_life_skill_module() {
    assert!(
        PROTOCOL_SCHEMA_SOURCES.contains(&"src/life_skill.rs"),
        "build.rs must hash src/life_skill.rs into PROTOCOL_SCHEMA_HASH"
    );
}

#[test]
fn client_life_commands_roundtrip_bincode_and_classify_idempotency() {
    let mutating = [
        ClientMsg::Life(LifeCommand::ChooseProfession {
            kind: WireLifeSkillKind::EquipForge,
        }),
        ClientMsg::Life(LifeCommand::RespecProfession {
            target: WireLifeSkillKind::BeastTaming,
            confirmed: true,
        }),
        ClientMsg::Life(LifeCommand::ExecuteForgeEquip {
            recipe_id: "forge_equip_standard".into(),
            appearance_id: "eq_weapon_qingfeng".into(),
        }),
        ClientMsg::Life(LifeCommand::ExecuteBrewMedicine {
            recipe_id: "alchemy_heal_bing".into(),
        }),
        ClientMsg::Life(LifeCommand::ExecuteCraftArtifact {
            recipe_id: "artifact_minor_tactic".into(),
            artifact_id: "art_suohun_bell".into(),
        }),
        ClientMsg::Life(LifeCommand::ExecuteRefineEssence {
            recipe_id: "artifact_refine_essence_minor".into(),
        }),
        ClientMsg::Life(LifeCommand::ExecuteTameLearnBook {
            pet_id: 9001,
            low_skill_id: "pet_sk_low_lifesteal".into(),
            protected_skill_id: Some("pet_sp_astral_cleave".into()),
        }),
        ClientMsg::Life(LifeCommand::ExecuteTameFusePets {
            main_pet_id: 9001,
            sub_pet_id: 9002,
        }),
        ClientMsg::Life(LifeCommand::CraftVigorTalisman { count: 2 }),
        ClientMsg::Life(LifeCommand::UseVigorTalisman { count: 1 }),
        ClientMsg::Life(LifeCommand::CreateCommission {
            target_crafter_char_id: Some(777),
            fee_silver: 25_000,
            payload: LifeCommissionPayload::TameLearnBook {
                pet_id: 9001,
                low_skill_id: "pet_sk_low_lifesteal".into(),
                protected_skill_id: Some("pet_sp_astral_cleave".into()),
            },
        }),
        ClientMsg::Life(LifeCommand::AcceptCommission {
            commission_id: 8801,
        }),
        ClientMsg::Life(LifeCommand::CancelCommission {
            commission_id: 8801,
        }),
    ];

    for (idx, msg) in mutating.iter().enumerate() {
        assert!(requires_idempotency(msg), "mutating cmd must require idempotency: {msg:?}");
        let raw = encode_frame((idx + 1) as u32, msg).expect("encode ClientMsg::Life");
        let (hdr, decoded): (_, ClientMsg) = decode_frame(&raw).expect("decode ClientMsg::Life");
        assert_eq!(hdr.seq, (idx + 1) as u32);
        assert_eq!(&decoded, msg);
    }

    let queries = [
        ClientMsg::Life(LifeCommand::QueryProfile),
        ClientMsg::Life(LifeCommand::QueryLeaderboard {
            kind: WireLifeSkillKind::BeastTaming,
            page: 1,
            page_size: 20,
        }),
        ClientMsg::Life(LifeCommand::QueryCommissions {
            profession: Some(WireLifeSkillKind::EquipForge),
            mine_only: false,
        }),
    ];
    for q in &queries {
        assert!(!requires_idempotency(q), "read-only query must not require idempotency");
        let raw = encode_frame(99, q).expect("encode query");
        let (_hdr, decoded): (_, ClientMsg) = decode_frame(&raw).expect("decode query");
        assert_eq!(&decoded, q);
    }
}

#[test]
fn server_life_events_roundtrip_and_cli_error_mapping_covers_life_codes() {
    let profile = LifeProfileView {
        profession: Some(WireLifeSkillKind::EquipForge),
        current_vigor: 540,
        max_vigor: 1000,
        daily_vigor_gained: 260,
        daily_talisman_used: 2,
        daily_talisman_limit: 5,
        season_score: 4820,
        lifetime_score: 19200,
        total_crafts: 62,
        current_rank: Some(1),
        best_rank: Some(1),
        bonus_bps: 1500,
        badge: WireLifeRankBadge::GoldSovereign,
        respec_ready_at_ms: None,
        active_rank_epoch: Some(1),
        active_rank_score: 5_000,
        live_cycle_rank: Some(2),
    };

    let inscription = LifeCraftInscriptionView {
        crafter_char_id: 1001,
        crafter_name: "剑侠客".into(),
        badge: WireLifeRankBadge::GoldSovereign,
        season_rank: Some(1),
    };
    assert_eq!(inscription.season_rank, Some(1));

    let events = [
        ServerMsg::Life(LifeServerEvent::ProfileSnapshot(profile.clone())),
        ServerMsg::Life(LifeServerEvent::VigorChanged {
            delta: 45,
            current_vigor: 585,
            max_vigor: 1000,
            reason: "野外 PVP 获胜".into(),
            capped_at_max: false,
        }),
        ServerMsg::Life(LifeServerEvent::TalismanCrafted {
            talismans_crafted: 2,
            vigor_spent: 200,
            silver_spent: 4000,
            current_vigor: 385,
        }),
        ServerMsg::Life(LifeServerEvent::TalismanUsed {
            talismans_consumed: 1,
            vigor_restored: 80,
            current_vigor: 465,
            daily_remaining_uses: 3,
        }),
        ServerMsg::Life(LifeServerEvent::ActionResult {
            action: WireLifeActionKind::ForgeEquip,
            vigor_spent: 80,
            score_gained: 140,
            bonus_bps_applied: 1500,
            result_grade: Some(Grade::Jia),
            created_uid: Some(50001),
            output_item_def_id: Some("eq_weapon_qingfeng".into()),
            output_quantity: 1,
            double_yield_triggered: false,
            summary: "金印魁首亲铸甲品神兵！".into(),
            profile: profile.clone(),
        }),
        ServerMsg::Life(LifeServerEvent::LeaderboardPage(LifeLeaderboardView {
            kind: WireLifeSkillKind::EquipForge,
            page: 1,
            page_size: 20,
            total_ranked: 150,
            entries: vec![LifeRankEntryView {
                rank: 1,
                char_id: 1001,
                char_name: "剑侠客".into(),
                season_score: 4820,
                lifetime_score: 19200,
                total_crafts: 62,
                bonus_bps: 1500,
                badge: WireLifeRankBadge::GoldSovereign,
            }],
            self_entry: None,
            next_rollover_epoch: 12,
            cycle_days: 7,
            published_epoch: Some(4),
            published_entries: vec![],
            published_self_entry: None,
        })),
        ServerMsg::Life(LifeServerEvent::CommissionUpdated {
            order: LifeCommissionView {
                commission_id: 8801,
                client_char_id: 2002,
                client_name: "灵羽仙子".into(),
                target_crafter_char_id: Some(1001),
                profession: WireLifeSkillKind::EquipForge,
                action: WireLifeActionKind::ForgeEquip,
                payload: LifeCommissionPayload::ForgeEquip {
                    recipe_id: "forge_equip_standard".into(),
                    appearance_id: "eq_weapon_qingfeng".into(),
                },
                fee_silver: 20_000,
                vigor_cost: 80,
                status: WireCommissionStatus::Open,
                expires_at_ms: 1_800_000_000_000,
                created_at_ms: 1_799_913_600_000,
            },
            summary: "仙坊代工委造单已创建".into(),
        }),
    ];

    for (idx, ev) in events.iter().enumerate() {
        let raw = encode_frame((idx + 10) as u32, ev).expect("encode ServerMsg::Life");
        let (_hdr, decoded): (_, ServerMsg) = decode_frame(&raw).expect("decode ServerMsg::Life");
        assert_eq!(&decoded, ev);
    }

    for code in [
        GameErrorCode::LifeProfessionAlreadyLearned,
        GameErrorCode::LifeProfessionNotLearned,
        GameErrorCode::LifeProfessionMismatch,
        GameErrorCode::LifeRespecOnCooldown,
        GameErrorCode::InsufficientVigor,
        GameErrorCode::VigorAlreadyFull,
        GameErrorCode::DailyTalismanLimitReached,
        GameErrorCode::CommissionNotFound,
        GameErrorCode::CommissionLockedOrExpired,
    ] {
        let mapped = map_game_error_for_cli(code, "business rejection");
        assert_eq!(mapped.exit_code, 2);
        assert_eq!(mapped.kind, DesensitizedErrorKind::BusinessRule);
        assert!(!mapped.retryable);
    }
}
