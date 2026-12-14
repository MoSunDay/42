//! TODO #8 verification: World/Party/Guild/Map chat protocol, structured `PartyRecruitCard`,
//! global recruitment queries, `AgentEventKind::{WorldRecruitMatch, PartyUpdated}`, and schema
//! fingerprint inclusion of `src/chat.rs`.

use game_data::ClassId;
use shared_proto::{
    decode_bincode_payload, decode_frame, encode_bincode_payload, encode_frame, AgentEventKind,
    ChatChannelKind, ClientMsg, PartyCommand, PartyGoalTag, PartyRecruitCard, ServerMsg,
    PROTOCOL_SCHEMA_SOURCES,
};

#[test]
fn schema_hash_sources_include_chat_module() {
    assert!(
        PROTOCOL_SCHEMA_SOURCES.contains(&"src/chat.rs"),
        "build.rs PROTOCOL_SCHEMA_SOURCES must include src/chat.rs"
    );
}

#[test]
fn world_chat_recruit_card_and_agent_events_roundtrip_binary_and_json() {
    let card = PartyRecruitCard {
        party_id: 88,
        leader_char_id: 1001,
        leader_name: "青云剑尊".into(),
        leader_class: ClassId::Tianjian,
        map_id: "M01".into(),
        goal_tag: PartyGoalTag::DailyActivities,
        activity_ids: vec!["five_peaks_purge".into(), "star_mansions".into()],
        needed_classes: vec![ClassId::Jishi, ClassId::Lingxu],
        min_members: 3,
        current_size: 2,
        max_size: 5,
        auto_approve: true,
        expires_at_ms: 1_800_000_180_000,
    };

    let c2s = [
        ClientMsg::SendChat {
            channel: ChatChannelKind::World,
            message: "五岳+星宿一条龙 2=3 来济世灵虚！".into(),
        },
        ClientMsg::SendChat {
            channel: ChatChannelKind::Party,
            message: "全员跟随，出发 M01！".into(),
        },
        ClientMsg::Party(PartyCommand::PostWorldRecruit {
            activity_ids: vec!["five_peaks_purge".into(), "star_mansions".into()],
            needed_classes: vec![ClassId::Jishi],
            min_members: 3,
            message: "五岳诛邪来奶 2=3".into(),
        }),
        ClientMsg::Party(PartyCommand::ListGlobalRecruits {
            activity_id: Some("five_peaks_purge".into()),
            goal_tag: Some(PartyGoalTag::DailyActivities),
        }),
        ClientMsg::SubscribeAgentEvents {
            kinds: vec![
                AgentEventKind::WorldRecruitMatch,
                AgentEventKind::PartyUpdated,
            ],
        },
    ];
    for (idx, msg) in c2s.iter().enumerate() {
        let frame = encode_frame(idx as u32 + 1, msg).expect("encode c2s");
        let (_, dec) = decode_frame::<ClientMsg>(&frame).expect("decode c2s");
        assert_eq!(&dec, msg);
        let raw = encode_bincode_payload(msg).expect("encode bincode c2s");
        let dec2: ClientMsg = decode_bincode_payload(&raw).expect("decode bincode c2s");
        assert_eq!(&dec2, msg);
    }

    let s2c = [
        ServerMsg::ChatBroadcast {
            channel: ChatChannelKind::World,
            sender_char_id: 1001,
            sender_name: "青云剑尊".into(),
            sender_class: ClassId::Tianjian,
            message: "五岳诛邪来奶 2=3".into(),
            sent_at_ms: 1_800_000_000_000,
            recruit_card: Some(card.clone()),
        },
        ServerMsg::GlobalRecruitList {
            recruits: vec![card.clone()],
        },
        ServerMsg::AgentAlert {
            kind: AgentEventKind::WorldRecruitMatch,
            summary: "五岳诛邪 2/5".into(),
            detail_json: r#"{"party_id":88}"# .into(),
        },
    ];
    for (idx, msg) in s2c.iter().enumerate() {
        let frame = encode_frame(idx as u32 + 20, msg).expect("encode s2c");
        let (_, dec) = decode_frame::<ServerMsg>(&frame).expect("decode s2c");
        assert_eq!(&dec, msg);
        let raw = encode_bincode_payload(msg).expect("encode bincode s2c");
        let dec2: ServerMsg = decode_bincode_payload(&raw).expect("decode bincode s2c");
        assert_eq!(&dec2, msg);
    }
}
