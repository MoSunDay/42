use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GemKind, Grade, MedicineCategory, PetRole};
use shared_proto::*;

#[test]
fn all_core_client_and_server_messages_roundtrip() {
    let client_msgs = vec![
        ClientMsg::Ping { client_time_ms: 1700000000 },
        ClientMsg::CreateChar { name: "灵虚子".into(), class_id: ClassId::Lingxu },
        ClientMsg::AllocateTalents {
            allocations: vec![
                TalentAllocation { talent_id: "lx_seal_medicine".into(), rank: 2 },
                TalentAllocation { talent_id: "lx_speed_mastery".into(), rank: 3 },
                TalentAllocation { talent_id: "lx_thunder_focus".into(), rank: 1 },
            ],
        },
        ClientMsg::EnterMap { map_id: "M06".into() },
        ClientMsg::InitiatePvp { target_char_id: 99 },
        ClientMsg::Activity(ActivityCommand::StartHexagramTrial { map_id: "M10".into(), spawn_id: 7 }),
        ClientMsg::SocketGem { equip_id: 101, gem_kind: GemKind::Chiyang, target_level: 7 },
        ClientMsg::ActivatePotential { equip_id: 101, confirmed: true },
        ClientMsg::ApplySpiritAnchorJade { equip_id: 101 },
        ClientMsg::EnlightenEquip { equip_id: 101, school: EnlightenmentSchool::Yanyang, stone_grade: Grade::A },
        ClientMsg::EquipArtifact { item_id: 501, slot_idx: 9 },
        ClientMsg::RechargeArtifact { target_slot_idx: 0, sacrifice_item_id: 502 },
        ClientMsg::SetPetLoadout { pet_id: 801, loadout_slot: 4 },
        ClientMsg::MarketListItem { item_id: 101, price_silver: 500_000 },
        ClientMsg::Guild(GuildCommand::SignupWar { target_map_id: "M06".into() }),
        ClientMsg::SubmitTurnCommand {
            battle_id: 77,
            turn: 3,
            char_cmd: TurnCommand::UseArtifact {
                artifact_slot: 0,
                target: UnitRef { side: BattleSide::TeamB, slot: 1 },
            },
            pet_cmd: Some(TurnCommand::UseMedicine {
                medicine_id: "med_cleanse_seal_a".into(),
                target: UnitRef { side: BattleSide::TeamA, slot: 0 },
            }),
        },
        ClientMsg::SubscribeAgentEvents {
            kinds: vec![AgentEventKind::SGradeDrop, AgentEventKind::Ambush, AgentEventKind::WarCountdown],
        },
    ];

    for (idx, msg) in client_msgs.iter().enumerate() {
        let encoded = encode_frame(idx as u32 + 1, msg).expect("encode C2S");
        let (hdr, decoded): (FrameHeader, ClientMsg) = decode_frame(&encoded).expect("decode C2S");
        assert_eq!(hdr.version, PROTOCOL_VERSION);
        assert_eq!(hdr.seq, idx as u32 + 1);
        assert_eq!(&decoded, msg);
    }

    let server_msgs = vec![
        ServerMsg::Pong { server_time_ms: 1700000100 },
        ServerMsg::Error {
            code: GameErrorCode::TargetIsMapOwnerProtected,
            message: "对方为本地图占领帮派，不可主动发起 PVP".into(),
        },
        ServerMsg::Error {
            code: GameErrorCode::GradeBelowATradeForbidden,
            message: "仅 A 级及以上物品允许交易".into(),
        },
        ServerMsg::CharSnapshot(Box::new(CharSnapshot {
            char_id: 1,
            name: "天剑客".into(),
            class_id: ClassId::Tianjian,
            hero_asset_id: "hero_jianxiake".into(),
            unlocked_skills: vec!["tianjian_triple_slash".into()],
            skill_points_total: 6,
            talents: vec![TalentAllocation { talent_id: "tj_single_focus".into(), rank: 3 }],
            stats: CombatStats { hp: 5200, mp: 1800, patk: 1350, pdef: 920, matk: 600, mdef: 760, spd: 640, crit_pct: 12, seal_hit_pct: 0, seal_resist_pct: 5, heal_pct: 0 },
            map_id: "M01".into(),
            pos_x: 10,
            pos_y: 12,
            silver: 1_200_000,
            guild_id: Some(10),
            guild_name: Some("青云仙盟".into()),
            equipment: vec![EquipSnapshot {
                item_id: 101,
                slot: EquipSlot::Weapon,
                name: "青锋灵剑".into(),
                grade: Grade::S,
                primary_value: 480,
                secondary_value: 420,
                affixes: vec![AffixRoll { affix_id: "affix_patk".into(), value: 88 }],
                gem_kind: Some(GemKind::Chiyang),
                gem_level: 8,
                potential_active: true,
                activated_war_epoch: Some(1),
                extension_charges: 2,
                enlightenment: Some(EnlightenmentView { school: EnlightenmentSchool::Yanyang, grade: Grade::A, value: 52 }),
                tradable: true,
                equipped: true,
            }],
            artifacts: vec![ArtifactSlotSnapshot {
                item_id: 501,
                artifact_id: "art_taiqing_vase".into(),
                grade: Grade::S,
                charges: 15,
                max_charges: 30,
                equipped_slot: Some(0),
                tradable: true,
            }],
            pets: vec![PetSnapshot {
                pet_id: 801,
                archetype_id: "pet_yunling".into(),
                name: "云灵团".into(),
                role: PetRole::SpeedSupport,
                grade: Grade::A,
                aptitude: 112,
                traits: vec!["swift_feed".into()],
                stats: CombatStats { hp: 3100, mp: 850, patk: 400, pdef: 500, matk: 400, mdef: 520, spd: 650, ..Default::default() },
                loadout_slot: Some(0),
                tradable: true,
            }],
            gems: vec![GemStack { gem_kind: GemKind::Chiyang, level: 5, count: 4, tradable: true }],
            medicines: vec![MedicineStack { medicine_id: "med_heal_a".into(), category: MedicineCategory::HealHp, grade: Grade::A, count: 20, tradable: true }],
            spirit_anchor_jades: 1,
            daily_quotas: vec![DailyQuotaEntry { activity_id: "hexagram_trials".into(), used_today: 1, daily_limit: 2, banked_charges: 2 }],
        })),
        ServerMsg::WarSettlement(WarSettlementReport {
            war_epoch: 1,
            map_winners: vec![("M06".into(), 10, "青云仙盟".into())],
            destroyed_count: 14,
            extended_count: 3,
            personal_items: vec![PotentialSettlementItem {
                item_id: 101,
                owner_char_id: 1,
                equip_name: "青锋灵剑".into(),
                destroyed: false,
                remaining_extensions: 1,
            }],
        }),
        ServerMsg::TurnResolution {
            battle_id: 77,
            turn: 3,
            events: vec![
                BattleEvent::ArtifactCast {
                    actor: UnitRef { side: BattleSide::TeamA, slot: 0 },
                    artifact_id: "art_taiqing_vase".into(),
                    rage_spent: 150,
                    pvp_charge_consumed: true,
                    remaining_charges: 14,
                },
                BattleEvent::MedicineApplied {
                    actor: UnitRef { side: BattleSide::TeamA, slot: 5 },
                    target: UnitRef { side: BattleSide::TeamA, slot: 0 },
                    medicine_id: "med_heal_a".into(),
                    category: MedicineCategory::HealHp,
                    battle_count: 3,
                    turn_count: 3,
                    reduction_pct: 25,
                    effective_value: 1350,
                    succeeded: true,
                },
                BattleEvent::MedicineResisted {
                    actor: UnitRef { side: BattleSide::TeamA, slot: 5 },
                    target: UnitRef { side: BattleSide::TeamA, slot: 0 },
                    medicine_id: "med_heal_a".into(),
                    turn_count: 3,
                    reduction_pct: 25,
                    fully_negated: false,
                },
            ],
            snapshot: BattleSnapshot {
                battle_id: 77,
                context: BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
                turn: 3,
                turn_deadline_secs: 30,
                seed: 20261210,
                units: vec![],
            },
        },
        ServerMsg::AgentAlert {
            kind: AgentEventKind::SGradeDrop,
            summary: "获得 S 级太虚定灵玉".into(),
            detail_json: r#"{"item":"taixu_spirit_anchor_jade"}"#.into(),
        },
    ];

    for (idx, msg) in server_msgs.iter().enumerate() {
        let encoded = encode_frame(idx as u32 + 100, msg).expect("encode S2C");
        let (hdr, decoded): (FrameHeader, ServerMsg) = decode_frame(&encoded).expect("decode S2C");
        assert_eq!(hdr.seq, idx as u32 + 100);
        assert_eq!(&decoded, msg);
    }
}

#[test]
fn rejects_oversized_frame_without_oom_and_checks_version_and_streaming() {
    // 1. Anti-OOM: craft a 10-byte header claiming 100 MB payload (no body allocated!)
    let mut bad_oom = Vec::new();
    bad_oom.extend_from_slice(&(100_000_000u32).to_be_bytes());
    bad_oom.extend_from_slice(&PROTOCOL_VERSION.to_be_bytes());
    bad_oom.extend_from_slice(&1u32.to_be_bytes());
    let err = decode_frame::<ClientMsg>(&bad_oom).unwrap_err();
    assert_eq!(
        err,
        ProtoError::FrameTooLarge {
            size: 100_000_000,
            max: MAX_FRAME_PAYLOAD_BYTES
        }
    );

    // 2. Encode-side anti-OOM guard
    let giant = ClientMsg::Guild(GuildCommand::Chat {
        message: "x".repeat(MAX_FRAME_PAYLOAD_BYTES + 1024),
    });
    assert!(matches!(encode_frame(1, &giant), Err(ProtoError::FrameTooLarge { .. })));

    // 3. Protocol version mismatch explicitly rejected
    let mut bad_ver = encode_frame(7, &ClientMsg::Ping { client_time_ms: 1 }).unwrap();
    bad_ver[4..6].copy_from_slice(&(PROTOCOL_VERSION + 99).to_be_bytes());
    assert_eq!(
        decode_frame::<ClientMsg>(&bad_ver).unwrap_err(),
        ProtoError::VersionMismatch {
            expected: PROTOCOL_VERSION,
            actual: PROTOCOL_VERSION + 99
        }
    );

    // 4. Incremental stream framing across fragmented chunks + multiple concatenated frames
    let f1 = encode_frame(1, &ClientMsg::Ping { client_time_ms: 111 }).unwrap();
    let f2 = encode_frame(2, &ClientMsg::EnterMap { map_id: "M01".into() }).unwrap();
    let mut stream = Vec::new();
    stream.extend_from_slice(&f1[..5]); // partial header
    assert!(try_decode_stream_frame::<ClientMsg>(&mut stream).unwrap().is_none());
    stream.extend_from_slice(&f1[5..]);
    stream.extend_from_slice(&f2);

    let (h1, m1) = try_decode_stream_frame::<ClientMsg>(&mut stream).unwrap().unwrap();
    assert_eq!(h1.seq, 1);
    assert_eq!(m1, ClientMsg::Ping { client_time_ms: 111 });

    let (h2, m2) = try_decode_stream_frame::<ClientMsg>(&mut stream).unwrap().unwrap();
    assert_eq!(h2.seq, 2);
    assert_eq!(m2, ClientMsg::EnterMap { map_id: "M01".into() });
    assert!(stream.is_empty());
}
