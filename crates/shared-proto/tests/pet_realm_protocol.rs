//! Binary & JSON roundtrip + schema fingerprint tests for XianPetRealm wire contracts.

use game_data::{Grade, PetRole};
use shared_proto::{
    decode_bincode_payload, decode_frame, encode_bincode_payload, encode_frame, AgentEventKind, BattleContext, BattleEvent, BattlePetMeta,
    BattleSide, BattleUnitSnapshot, ClientMsg, CombatStats, GameErrorCode, PetRatingBreakdown,
    PetRealmSpawnState, PetRealmSpawnView, PetSnapshot, ServerMsg, TurnCommand, UnitRef,
    WildCaptureMeta, PROTOCOL_SCHEMA_FINGERPRINT, PROTOCOL_SCHEMA_SOURCES,
};

#[test]
fn pet_realm_client_and_server_messages_roundtrip_over_binary_and_json() {
    let target = UnitRef {
        side: BattleSide::TeamB,
        slot: 5,
    };
    let actor = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };

    let c2s = [
        ClientMsg::QueryPetRealmStatus {
            map_id: "L01".into(),
        },
        ClientMsg::EngagePetRealmSpawn { spawn_id: 77 },
        ClientMsg::UsePetLureIncense,
        ClientMsg::SubscribeAgentEvents {
            kinds: vec![AgentEventKind::PetRealmHourlySpawn],
        },
        ClientMsg::SubmitTurnCommand {
            battle_id: 901,
            turn: 3,
            char_cmd: TurnCommand::CapturePet {
                target,
                tool_item_def_id: Some("item_pet_capture_jade_net".into()),
            },
            pet_cmd: Some(TurnCommand::Defend),
        },
    ];
    for (idx, msg) in c2s.iter().enumerate() {
        let frame = encode_frame(idx as u32 + 1, msg).expect("encode c2s");
        let (hdr, decoded): (_, ClientMsg) = decode_frame(&frame).expect("decode c2s");
        assert_eq!(hdr.seq, idx as u32 + 1);
        assert_eq!(&decoded, msg);
        let raw = encode_bincode_payload(msg).expect("bincode encode");
        let back: ClientMsg = decode_bincode_payload(&raw).expect("bincode decode");
        assert_eq!(&back, msg);
    }

    let spawn_view = PetRealmSpawnView {
        spawn_id: 77,
        wave_hour_epoch: 499_210,
        archetype_id: "pet_jiuwei".into(),
        pet_name: "九尾灵狐".into(),
        asset_id: "pet_linghu".into(),
        grade: Grade::Yi,
        rating_score: 188,
        pos_x: 28,
        pos_y: 21,
        state: PetRealmSpawnState::Available,
        engaged_by_name: None,
        expires_at_ms: 1_800_000_000_000,
    };
    let pet_snap = PetSnapshot {
        pet_id: 0x0300_0000_0000_0042,
        archetype_id: "pet_jiuwei".into(),
        name: "九尾灵狐".into(),
        role: PetRole::SpeedSupport,
        grade: Grade::Yi,
        aptitude: 112,
        traits: vec![],
        skills: vec!["p_magic_amp_high".into(), "p_magic_crit_low".into()],
        rating_score: 188,
        rating_breakdown: PetRatingBreakdown {
            aptitude_score: 75,
            skill_count_score: 42,
            skill_tier_score: 71,
            total_score: 188,
        },
        generation: 1,
        burn_active: false,
        burn_war_epoch: None,
        stats: CombatStats::default(),
        loadout_slot: None,
        tradable: true,
    };

    let s2c = [
        ServerMsg::PetRealmStatus {
            map_id: "L01".into(),
            active_spawns: vec![spawn_view.clone()],
            next_hourly_spawn_ms: 1_800_003_600_000,
            lure_expires_at_ms: Some(1_800_001_800_000),
            hidden_step_aura_pct: 64,
        },
        ServerMsg::PetRealmSpawnUpdate {
            map_id: "L01".into(),
            spawn: Some(spawn_view),
            notice: "【万灵栖境】乙品九尾灵狐现身万灵古坛！".into(),
        },
        ServerMsg::PetCapturedNotice {
            pet: pet_snap,
            source: "hourly_boss".into(),
            escrowed: true,
        },
        ServerMsg::Error {
            code: GameErrorCode::TargetNotCapturable,
            message: "目标不可捕捉".into(),
        },
        ServerMsg::Error {
            code: GameErrorCode::PetRosterFull,
            message: "随身灵兽栏已满".into(),
        },
        ServerMsg::Error {
            code: GameErrorCode::PetRealmSpawnUnavailable,
            message: "该整点明雷已被挑战或已消失".into(),
        },
    ];
    for (idx, msg) in s2c.iter().enumerate() {
        let frame = encode_frame(idx as u32 + 10, msg).expect("encode s2c");
        let (_, decoded): (_, ServerMsg) = decode_frame(&frame).expect("decode s2c");
        assert_eq!(&decoded, msg);
    }

    let ctx = BattleContext::PetRealm {
        map_id: "L01".into(),
        is_hourly_boss: true,
        spawn_id: Some(77),
    };
    assert!(!ctx.is_pvp(), "PetRealm battles never consume PVP artifact charges");

    let evt = BattleEvent::CaptureAttempted {
        actor,
        target,
        tool_item_def_id: Some("item_pet_capture_jade_net".into()),
        rate_bps: 7400,
        success: true,
        escrowed_until_victory: true,
        pet_name: "九尾灵狐".into(),
        grade: Some(Grade::Yi),
    };
    let evt_raw = encode_bincode_payload(&evt).unwrap();
    let evt_back: BattleEvent = decode_bincode_payload(&evt_raw).unwrap();
    assert_eq!(evt_back, evt);

    let meta = WildCaptureMeta {
        capturable: true,
        is_hourly_boss: true,
        archetype_id: "pet_jiuwei".into(),
        revealed_grade: Some(Grade::Yi),
        revealed_rating_score: Some(188),
        skill_count: 5,
        escrow_locked: false,
    };
    let snap = BattleUnitSnapshot {
        unit_ref: target,
        is_pet: true,
        name: "九尾灵狐".into(),
        class_id: None,
        asset_id: "pet_linghu".into(),
        hp: 800,
        max_hp: 2000,
        mp: 400,
        max_mp: 400,
        rage: 0,
        max_rage: 150,
        shield: 0,
        alive: true,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: vec![],
        formation_pos: Default::default(),
        party_effect: Default::default(),
        equipped_appearances: vec![],
        appearance: None,
        pet_meta: Some(BattlePetMeta {
            skills: vec![],
            grade: Some(Grade::Yi),
            rating_score: 188,
            burn_active: false,
            wild_capture: Some(meta.clone()),
        }),
        role_tag: None,
        linked_group: None,
        death_policy: shared_proto::DeathExitPolicy::ExitOnDeath,
    };
    assert_eq!(snap.wild_capture_meta(), Some(&meta));
    assert!(PROTOCOL_SCHEMA_SOURCES.contains(&"src/pet_realm.rs"));
    assert_eq!(PROTOCOL_SCHEMA_FINGERPRINT.len(), 64);
}
