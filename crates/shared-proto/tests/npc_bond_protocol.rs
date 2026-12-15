use game_data::{ChallengeStar, ClassId, NpcPersonality};
use shared_proto::{
    decode_frame, encode_frame, ClientMsg, NpcBondClientMsg, NpcBondServerMsg,
    NpcBondSummaryView, NpcEventChoiceView, NpcRandomEventView, ServerMsg,
    PROTOCOL_SCHEMA_FINGERPRINT, PROTOCOL_SCHEMA_SOURCES,
};

#[test]
fn npc_bond_schema_is_hashed_and_messages_roundtrip() {
    assert_eq!(PROTOCOL_SCHEMA_FINGERPRINT.len(), 64);
    assert!(PROTOCOL_SCHEMA_SOURCES.contains(&"src/npc_bond.rs"));

    let c2s = vec![
        ClientMsg::NpcBond(NpcBondClientMsg::QueryRoster),
        ClientMsg::NpcBond(NpcBondClientMsg::InspectNpc { npc_id: "npc_m01_forge_master".into() }),
        ClientMsg::NpcBond(NpcBondClientMsg::TalkNpc { npc_id: "npc_m01_forge_master".into() }),
        ClientMsg::NpcBond(NpcBondClientMsg::RespondDialogueEvent { event_id: 42, choice_idx: 1 }),
        ClientMsg::NpcBond(NpcBondClientMsg::InviteNpcToParty { npc_id: "npc_m02_qingqiu_envoy".into() }),
        ClientMsg::NpcBond(NpcBondClientMsg::DismissNpcFromParty { npc_id: "npc_m02_qingqiu_envoy".into() }),
        ClientMsg::NpcBond(NpcBondClientMsg::GiftNpc { npc_id: "npc_m02_qingqiu_envoy".into() }),
    ];
    for (i, msg) in c2s.into_iter().enumerate() {
        let raw = encode_frame(i as u32 + 1, &msg).unwrap();
        let (_, dec): (_, ClientMsg) = decode_frame(&raw).unwrap();
        assert_eq!(dec, msg);
    }

    let s2c = vec![
        ServerMsg::NpcBond(NpcBondServerMsg::RosterSync {
            day_key: 20261215,
            talked_today_count: 3,
            daily_talk_limit: 10,
            talked_npc_ids: vec!["npc_m01_forge_master".into()],
            player_aligned_star: ChallengeStar::Star4Bing,
            player_rating_label: "丙".into(),
            player_pet_rating_label: "丙".into(),
            bonds: vec![NpcBondSummaryView {
                npc_id: "npc_m01_forge_master".into(),
                name: "锻造铁匠".into(),
                title: "天京神兵铸师".into(),
                map_id: "M01".into(),
                pos_x: 9,
                pos_y: 13,
                class_id: ClassId::Tianjian,
                personality: NpcPersonality::Martial,
                affinity: 165,
                stage_label: "友善相交".into(),
                invite_probability_pct: 64,
                talked_today: true,
                gifted_today: false,
                in_player_party: false,
                rating_label: "丙".into(),
                pet_archetype_id: "pet_rongyan_idol".into(),
                pet_name: "赤炉镇岳".into(),
                pet_rating_label: "丙".into(),
                pk_wins: 1,
                pk_losses: 0,
                party_battles: 2,
            }],
        }),
        ServerMsg::NpcBond(NpcBondServerMsg::TalkOutcome {
            npc_id: "npc_m01_forge_master".into(),
            dialogue_line: "炉火正旺！".into(),
            affinity_delta: 15,
            new_affinity: 180,
            stage_label: "友善相交".into(),
            talked_today_count: 4,
            daily_talk_limit: 10,
            already_talked_today: false,
            limit_reached: false,
            event: Some(NpcRandomEventView {
                event_id: 99,
                npc_id: "npc_m01_forge_master".into(),
                event_kind: "pk_challenge".into(),
                title: "突发切磋 · 以武会友 (PK)".into(),
                prompt: "来战！".into(),
                choices: vec![
                    NpcEventChoiceView { choice_idx: 1, label: "应战".into() },
                    NpcEventChoiceView { choice_idx: 0, label: "婉拒".into() },
                ],
                resolved: false,
            }),
        }),
    ];
    for (i, msg) in s2c.into_iter().enumerate() {
        let raw = encode_frame(i as u32 + 1, &msg).unwrap();
        let (_, dec): (_, ServerMsg) = decode_frame(&raw).unwrap();
        assert_eq!(dec, msg);
    }
}
