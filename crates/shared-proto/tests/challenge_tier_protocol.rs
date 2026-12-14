//! Binary Wire Frame v1/v2 roundtrip, idempotency envelope wrapping,
//! legacy `ActivityCommand` preservation, and schema fingerprint tests for XianTier protocol messages.

use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::{
    decode_bincode_payload, decode_frame, decode_raw_frame_v2, derive_idempotency_key,
    encode_bincode_payload, encode_frame, encode_raw_frame_v2, requires_idempotency,
    unwrap_idempotent_payload, wrap_idempotent_payload, ActivityCommand,
    ChallengeDialogueOfferView, ChallengeStarOptionView, ChallengeStarRecordView,
    ChallengeTierCommand, ChallengeTierServerEvent, ClientMsg, ServerMsg, FLAG_BUSINESS,
    FLAG_HAS_IDEMPOTENCY, PROTOCOL_SCHEMA_SOURCES,
};

#[test]
fn schema_hash_includes_challenge_tier_modules() {
    assert!(
        PROTOCOL_SCHEMA_SOURCES.contains(&"../game-data/src/challenge_tier_schema.rs"),
        "build.rs must hash challenge_tier_schema.rs into PROTOCOL_SCHEMA_HASH"
    );
    assert!(
        PROTOCOL_SCHEMA_SOURCES.contains(&"src/challenge_tier.rs"),
        "build.rs must hash src/challenge_tier.rs into PROTOCOL_SCHEMA_HASH"
    );
}

#[test]
fn challenge_tier_commands_roundtrip_v1_v2_and_classify_idempotency() {
    let start_cmds = [
        ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind: DialogueChallengeKind::StarMansion,
            star: Some(ChallengeStar::Star7JiaPlus),
            map_id: "M06".into(),
            spawn_id: Some(42),
            floor: None,
            interactive: true,
        }),
        ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind: DialogueChallengeKind::NineHeavensTower,
            star: Some(ChallengeStar::Star6Jia),
            map_id: "M01".into(),
            spawn_id: None,
            floor: Some(35),
            interactive: false,
        }),
        ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
            kind: DialogueChallengeKind::FivePeaksPurge,
            star: None,
            map_id: "M01".into(),
            spawn_id: None,
            floor: None,
            interactive: false,
        }),
    ];

    for (idx, msg) in start_cmds.iter().enumerate() {
        assert!(requires_idempotency(msg), "StartChallenge must require idempotency");
        let raw = encode_frame((idx + 1) as u32, msg).expect("encode v1 StartChallenge");
        let (hdr, decoded): (_, ClientMsg) = decode_frame(&raw).expect("decode v1 StartChallenge");
        assert_eq!(hdr.seq, (idx + 1) as u32);
        assert_eq!(&decoded, msg);

        let payload = encode_bincode_payload(msg).unwrap();
        let key = derive_idempotency_key("acct_1", "challenge_start", &(idx as u64).to_be_bytes());
        let wrapped = wrap_idempotent_payload(key, &payload).unwrap();
        let v2_bytes = encode_raw_frame_v2(
            FLAG_BUSINESS | FLAG_HAS_IDEMPOTENCY,
            (idx + 100) as u64,
            1,
            [0x11u8; 32],
            &wrapped,
        )
        .unwrap();
        let (v2_hdr, v2_payload) = decode_raw_frame_v2(&v2_bytes).unwrap();
        assert_eq!(v2_hdr.flags & FLAG_HAS_IDEMPOTENCY, FLAG_HAS_IDEMPOTENCY);
        let (got_key, inner) = unwrap_idempotent_payload(v2_payload).unwrap();
        assert_eq!(got_key, key);
        let decoded_v2: ClientMsg = decode_bincode_payload(inner).unwrap();
        assert_eq!(&decoded_v2, msg);
    }

    let read_cmds = [
        ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind: DialogueChallengeKind::HexagramTrial,
            map_id: "M10".into(),
            spawn_id: Some(7),
            floor: None,
        }),
        ClientMsg::ChallengeTier(ChallengeTierCommand::QueryStarRecords),
    ];
    for (idx, msg) in read_cmds.iter().enumerate() {
        assert!(!requires_idempotency(msg), "read-only query must not require idempotency");
        let raw = encode_frame((idx + 10) as u32, msg).expect("encode read query");
        let (_, decoded): (_, ClientMsg) = decode_frame(&raw).expect("decode read query");
        assert_eq!(&decoded, msg);
    }
}

#[test]
fn challenge_tier_server_events_and_legacy_activity_commands_roundtrip() {
    let offer = ChallengeDialogueOfferView {
        kind: DialogueChallengeKind::StarMansion,
        npc_name: "青龙·角木蛟".into(),
        dialogue_greeting: "星象垂天，请择星试炼！".into(),
        map_id: "M06".into(),
        spawn_id: Some(99),
        floor: None,
        default_star: ChallengeStar::Star4Bing,
        recommended_star: ChallengeStar::Star6Jia,
        highest_cleared_star: Some(ChallengeStar::Star6Jia),
        first_clear_stars_mask: 0b0011_1111,
        remaining_daily_quota: 3,
        daily_limit: 3,
        multi_stage_lock: false,
        options: vec![
            ChallengeStarOptionView {
                star: ChallengeStar::Star1WuMinus,
                tiangan_label: "戊-".into(),
                label: "1★ 戊- · 初窥门径".into(),
                equip_summary: "戊品微弱 (85%)".into(),
                gem_level: 0,
                gem_summary: "0 宝石".into(),
                burn_active: false,
                potential_active: false,
                pet_summary: "戊品弱化灵兽 (1~2低技)".into(),
                artifact_slots: 0,
                silver_mult_bps: 6000,
                material_qty_mult_bps: 6500,
                extra_roll_summary: "标准掉落池".into(),
                rare_treasure_mult_bps: 5000,
                vigor_mult_bps: 8000,
                recommended_power_hint: "稳操胜券".into(),
                unlocked: true,
                cleared_before: true,
            },
            ChallengeStarOptionView {
                star: ChallengeStar::Star7JiaPlus,
                tiangan_label: "甲+".into(),
                label: "7★ 甲+ · 燃魂破劫".into(),
                equip_summary: "全套甲品燃烧 (+10%)".into(),
                gem_level: 10,
                gem_summary: "10 级满宝石（潜能激活 +50%）".into(),
                burn_active: true,
                potential_active: true,
                pet_summary: "甲品燃魂燃烧 (+10% · 9技/2特技)".into(),
                artifact_slots: 10,
                silver_mult_bps: 28000,
                material_qty_mult_bps: 26000,
                extra_roll_summary: "必 +1 掷骰（+40% 额外）· 高品权重 +50%".into(),
                rare_treasure_mult_bps: 22000,
                vigor_mult_bps: 13500,
                recommended_power_hint: "背水一战".into(),
                unlocked: true,
                cleared_before: false,
            },
        ],
    };

    let events = [
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::DialogueOffer(Box::new(offer))),
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::StarRecords {
            records: vec![ChallengeStarRecordView {
                kind: DialogueChallengeKind::HexagramTrial,
                highest_cleared_star: Some(ChallengeStar::Star7JiaPlus),
                first_clear_stars_mask: 0b0111_1111,
                total_clears: 18,
                fastest_turns_highest: Some(9),
            }],
        }),
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::BattleTierAssigned {
            battle_id: 1001,
            kind: DialogueChallengeKind::StarMansion,
            star: ChallengeStar::Star7JiaPlus,
            tiangan_label: "甲+".into(),
            equip_summary: "全套甲品燃烧 (+10%)".into(),
            gem_level: 10,
            burn_active: true,
            pet_summary: "甲品燃魂燃烧 (+10% · 9技/2特技)".into(),
            silver_mult_bps: 28000,
            material_qty_mult_bps: 26000,
            extra_roll_summary: "必 +1 掷骰".into(),
        }),
        ServerMsg::ChallengeTier(ChallengeTierServerEvent::FirstClearMilestone {
            kind: DialogueChallengeKind::StarMansion,
            star: ChallengeStar::Star7JiaPlus,
            title_banner: "【全服捷报】首次破境 7★ 甲+ 二十八宿！".into(),
            bonus_summary: vec!["银两 +80,000".into()],
        }),
    ];

    for (idx, ev) in events.iter().enumerate() {
        let raw = encode_frame((idx + 1) as u32, ev).expect("encode ServerMsg::ChallengeTier");
        let (_, decoded): (_, ServerMsg) = decode_frame(&raw).expect("decode ServerMsg::ChallengeTier");
        assert_eq!(&decoded, ev);
    }

    let legacy = ClientMsg::Activity(ActivityCommand::StartStarMansion {
        map_id: "M06".into(),
        spawn_id: 1,
    });
    let raw = encode_frame(1, &legacy).expect("legacy ActivityCommand still encodes");
    let (_, back): (_, ClientMsg) = decode_frame(&raw).expect("legacy ActivityCommand still decodes");
    assert_eq!(back, legacy);
}
