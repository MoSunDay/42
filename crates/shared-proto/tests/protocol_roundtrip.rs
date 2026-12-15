use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GemKind, Grade, MedicineCategory, PetRole};
use shared_proto::*;

#[test]
fn all_core_client_and_server_messages_roundtrip() {
    let client_msgs = vec![
        ClientMsg::Ping { client_time_ms: 1700000000 },
        ClientMsg::CreateChar { name: "灵虚子".into(), class_id: ClassId::Lingxu },
        ClientMsg::CreateWanderer {
            name: "白衣剑心".into(),
            appearance: default_appearance_for_gender(HeroGender::Female),
        },
        ClientMsg::SelectSect { class_id: ClassId::Tianjian },
        ClientMsg::UpdateAppearance {
            appearance: default_appearance_for_gender(HeroGender::Male),
        },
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
        ClientMsg::Activity(ActivityCommand::StartInteractiveBattle { encounter: "dao_sparring".into() }),
        ClientMsg::SocketGem { equip_id: 101, gem_kind: GemKind::Chiyang, target_level: 7 },
        ClientMsg::ActivatePotential { equip_id: 101, confirmed: true },
        ClientMsg::ApplySpiritAnchorJade { equip_id: 101 },
        ClientMsg::EnlightenEquip { equip_id: 101, school: EnlightenmentSchool::Yanyang, stone_grade: Grade::Yi },
        ClientMsg::EquipArtifact { item_id: 501, slot_idx: 9 },
        ClientMsg::RechargeArtifact { target_slot_idx: 0, sacrifice_item_id: 502 },
        ClientMsg::SetPetLoadout { pet_id: 801, loadout_slot: 4 },
        ClientMsg::FusePets { main_pet_id: 801, sub_pet_id: 802 },
        ClientMsg::UsePetUpgradePill { pet_id: 803 },
        ClientMsg::LearnPetBook { pet_id: 803, skill_id: "p_might_low".into() },
        ClientMsg::IgnitePetBurn { pet_id: 803, confirmed: true },
        ClientMsg::ReleasePet { pet_id: 804 },
        ClientMsg::MarketListItem { item_id: 101, price_silver: 500_000 },
        ClientMsg::Guild(GuildCommand::SignupWar { target_map_id: "M06".into() }),
        ClientMsg::Party(PartyCommand::Create {
            goal_tag: PartyGoalTag::FivePeaks,
            auto_approve: true,
        }),
        ClientMsg::Party(PartyCommand::SetMemberPosition {
            member_char_id: 2,
            pos: FormationPos::new(3, 0),
        }),
        ClientMsg::Party(PartyCommand::SetMemberEffect {
            member_char_id: 2,
            effect: PartyEffectKind::Offense,
        }),
        ClientMsg::Party(PartyCommand::ApplyEffectToAll {
            effect: PartyEffectKind::Speed,
        }),
        ClientMsg::Party(PartyCommand::ApplyFormationPreset {
            preset_id: "spearhead_rush".into(),
        }),
        ClientMsg::Party(PartyCommand::SetAway),
        ClientMsg::Party(PartyCommand::ReturnToParty),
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
        ClientMsg::SubmitTeamTurnCommands {
            battle_id: 77,
            turn: 4,
            commands: vec![
                (
                    UnitRef { side: BattleSide::TeamA, slot: 0 },
                    TurnCommand::UseSkill {
                        skill_id: "tianjian_triple_slash".into(),
                        target: UnitRef { side: BattleSide::TeamB, slot: 0 },
                    },
                ),
                (
                    UnitRef { side: BattleSide::TeamA, slot: 5 },
                    TurnCommand::BasicAttack {
                        target: UnitRef { side: BattleSide::TeamB, slot: 0 },
                    },
                ),
                (
                    UnitRef { side: BattleSide::TeamA, slot: 1 },
                    TurnCommand::UseSkill {
                        skill_id: "jishi_spring_rain".into(),
                        target: UnitRef { side: BattleSide::TeamA, slot: 0 },
                    },
                ),
            ],
        },
        ClientMsg::SetBattleCommandMark {
            battle_id: 77,
            target: Some(UnitRef { side: BattleSide::TeamB, slot: 0 }),
            mark_id: Some("focus".into()),
            custom_label: Some("先集火".into()),
        },
        ClientMsg::SetBattleDeputyCommander {
            battle_id: 77,
            deputy_char_id: 42,
            authorized: true,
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
            sect_chosen: true,
            hero_asset_id: "hero_jianxiake".into(),
            appearance: HeroAppearance::default(),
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
                item_def_id: "eq_weapon_qingfeng_sword".into(),
                slot: EquipSlot::Weapon,
                name: "甲品·青锋流霜剑".into(),
                grade: Grade::Jia,
                appearance_id: "app_weapon_qingfeng_sword".into(),
                identified: true,
                primary_value: 462,
                secondary_value: 415,
                affixes: vec![],
                gem_kind: Some(GemKind::Chiyang),
                gem_level: 8,
                potential_active: true,
                activated_war_epoch: Some(1),
                extension_charges: 2,
                burn_active: true,
                burn_war_epoch: Some(1),
                burn_renewal_charges: 1,
                burn_withered_epoch: None,
                enlightenment: Some(EnlightenmentView { school: EnlightenmentSchool::Yanyang, grade: Grade::Yi, value: 52 }),
                tradable: true,
                equipped: true,
                container: ItemContainer::Equipped,
                crafter_name: None,
                crafter_badge: None,
                guaranteed_min_grade: None,
            }],
            artifacts: vec![ArtifactSlotSnapshot {
                item_id: 501,
                item_def_id: "art_taiqing_vase".into(),
                artifact_id: "art_taiqing_vase".into(),
                grade: Grade::Jia,
                charges: 15,
                max_charges: 30,
                equipped_slot: Some(0),
                tradable: true,
                container: ItemContainer::Equipped,
            }],
            pets: vec![PetSnapshot {
                pet_id: 801,
                archetype_id: "pet_yunling".into(),
                name: "云灵团".into(),
                role: PetRole::SpeedSupport,
                grade: Grade::Yi,
                aptitude: 112,
                traits: vec!["swift_feed".into()],
                skills: vec!["sp_gale_purify".into(), "p_swift_feed_high".into()],
                rating_score: 171,
                rating_breakdown: PetRatingBreakdown {
                    aptitude_score: 75,
                    skill_count_score: 16,
                    skill_tier_score: 30,
                    total_score: 121,
                },
                generation: 2,
                burn_active: true,
                burn_war_epoch: Some(1),
                stats: CombatStats { hp: 3100, mp: 850, patk: 400, pdef: 500, matk: 400, mdef: 520, spd: 650, ..Default::default() },
                loadout_slot: Some(0),
                tradable: false,
            }],
            gems: vec![GemStack { gem_kind: GemKind::Chiyang, level: 5, count: 4, tradable: true }],
            medicines: vec![MedicineStack { medicine_id: "med_heal_a".into(), category: MedicineCategory::HealHp, grade: Grade::Yi, count: 20, tradable: true }],
            spirit_anchor_jades: 1,
            burn_renewal_elixirs: 2,
            crafting_materials: vec![MaterialStack { material_id: "mat_baicao_cloud_silk".into(), count: 4 }],
            pet_upgrade_pills: 3,
            pet_skill_books: vec![PetBookStack { skill_id: "p_might_low".into(), count: 2 }],
            inventory: InventoryView {
                bag_capacity: 120,
                warehouse_capacity: 200,
                stacks: vec![
                    ItemStackEntry {
                        item_def_id: "gem_chiyang_lv05".into(),
                        count: 4,
                        bound: false,
                        container: ItemContainer::Bag,
                    },
                    ItemStackEntry {
                        item_def_id: "mat_baicao_cloud_silk".into(),
                        count: 10,
                        bound: false,
                        container: ItemContainer::Warehouse,
                    },
                ],
                equip_uids: vec![101],
                artifact_uids: vec![501],
            },
            daily_quotas: vec![DailyQuotaEntry { activity_id: "hexagram_trials".into(), used_today: 1, daily_limit: 2, banked_charges: 2 }],
            forge_sacrifice: Default::default(),
        })),
        ServerMsg::PetSkillUpgraded {
            pet_id: 803,
            from_skill_id: "p_might_low".into(),
            to_skill_id: "p_might_high".into(),
            old_grade: Grade::Bing,
            new_grade: Grade::Yi,
            new_rating_score: 171,
            remaining_pills: 2,
        },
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
            destroyed_pets_count: 2,
            personal_pets: vec![PetBurnSettlementItem {
                pet_id: 201,
                owner_char_id: 1,
                pet_name: "九尾灵狐".into(),
                grade: Grade::Yi,
                destroyed: true,
            }],
            withered_burn_count: 1,
            renewed_burn_count: 1,
            personal_burn_items: vec![EquipBurnSettlementItem {
                item_id: 101,
                owner_char_id: 1,
                equip_name: "甲品·青锋流霜剑".into(),
                withered: false,
                remaining_renewals: 0,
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
                encounter_summary: Some("星宿三元同陨".into()),
            },
        },
        ServerMsg::AgentAlert {
            kind: AgentEventKind::SGradeDrop,
            summary: "获得 S 级太虚定灵玉".into(),
            detail_json: r#"{"item":"taixu_spirit_anchor_jade"}"#.into(),
        },
        ServerMsg::PartySnapshot(Some(PartySnapshot {
            party_id: 42,
            leader_char_id: 1,
            goal_tag: PartyGoalTag::GuildWar,
            auto_approve: false,
            in_battle: false,
            members: vec![PartyMemberView {
                char_id: 1,
                slot_idx: 0,
                name: "天剑客".into(),
                class_id: ClassId::Tianjian,
                hero_asset_id: "hero_jianxiake".into(),
                guild_id: Some(10),
                guild_name: Some("青云仙盟".into()),
                map_id: "M01".into(),
                pos_x: 10,
                pos_y: 12,
                status: PartyMemberStatus::Leader,
                formation_pos: FormationPos::new(2, 0),
                effect: PartyEffectKind::Offense,
                in_battle: false,
                is_npc: false,
                npc_id: None,
                rating_label: String::new(),
                pet_name: None,
                pet_archetype_id: None,
                affinity: 0,
            }],
            pending_applications: vec![PartyApplicationView {
                char_id: 2,
                name: "灵虚子".into(),
                class_id: ClassId::Lingxu,
                guild_name: Some("青云仙盟".into()),
                requested_at_ms: 1700000123,
            }],
        })),
        ServerMsg::PartyInviteReceived(PartyInviteView {
            party_id: 42,
            leader_char_id: 1,
            leader_name: "天剑客".into(),
            goal_tag: PartyGoalTag::GuildWar,
            member_count: 1,
            max_size: 5,
        }),
        ServerMsg::PartyList {
            parties: vec![PartySummaryView {
                party_id: 42,
                leader_char_id: 1,
                leader_name: "天剑客".into(),
                leader_class: ClassId::Tianjian,
                map_id: "M01".into(),
                goal_tag: PartyGoalTag::GuildWar,
                auto_approve: false,
                member_count: 3,
                max_size: 5,
                in_battle: false,
            }],
        },
        ServerMsg::PartyEventNotice {
            message: "队长切换阵形为【破军锋矢】".into(),
        },
        ServerMsg::Error {
            code: GameErrorCode::PartyFollowerCannotMove,
            message: "跟随队长中无法自由移动，请先暂离".into(),
        },
        ServerMsg::MapEntered {
            map_id: "M01".into(),
            is_pvp: false,
            owner_guild_id: None,
            owner_guild_name: None,
            entities: vec![EntitySummary {
                char_id: 1,
                name: "天剑客".into(),
                class_id: ClassId::Tianjian,
                sect_chosen: true,
                hero_asset_id: "hero_jianxiake".into(),
                appearance: HeroAppearance::default(),
                pos_x: 10,
                pos_y: 12,
                guild_id: Some(10),
                guild_name: Some("青云仙盟".into()),
                is_map_owner_guild: false,
                in_battle: false,
                has_potential_aura: true,
                party_id: Some(42),
                is_party_leader: true,
                party_follow_index: Some(0),
                equipped_appearances: vec![EquippedAppearanceEntry {
                    slot: EquipSlot::Armor,
                    appearance_id: "app_armor_qingyun_robe".into(),
                    grade: Grade::Jia,
                    burn_active: true,
                }],
            }],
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

#[test]
fn inventory_action_and_view_roundtrip_supports_arbitrary_new_item_def_ids() {
    let actions = [ClientMsg::Inventory(InventoryAction::QueryInventory),
        ClientMsg::Inventory(InventoryAction::MoveContainer {
            target: InventoryMoveTarget::Stack {
                item_def_id: "mat_future_celestial_jade".into(),
                bound: Some(false),
                qty: 12,
            },
            from: ItemContainer::Bag,
            to: ItemContainer::Warehouse,
        }),
        ClientMsg::Inventory(InventoryAction::MoveContainer {
            target: InventoryMoveTarget::Instance {
                item_uid: (0x01u64 << 44) | 99,
            },
            from: ItemContainer::Warehouse,
            to: ItemContainer::Bag,
        }),
        ClientMsg::Inventory(InventoryAction::UseItem {
            item_def_id: "treasure_taixu_spirit_anchor_jade".into(),
            qty: 1,
            target_uid: Some((0x01u64 << 44) | 7),
        }),
        ClientMsg::Inventory(InventoryAction::BatchSalvage {
            targets: vec![
                InventorySalvageTarget::Equipment { item_uid: (0x01u64 << 44) | 12 },
                InventorySalvageTarget::Stack {
                    item_def_id: "stone_enlighten_yanyang_ding".into(),
                    bound: true,
                    qty: 3,
                },
            ],
        }),
        ClientMsg::Inventory(InventoryAction::SortContainer {
            container: ItemContainer::Warehouse,
        }),
        ClientMsg::Inventory(InventoryAction::OpenContainerItem {
            item_def_id: "box_minor_artifact_choice".into(),
            qty: 1,
            choice_item_def_id: Some("art_chengfeng_seal".into()),
        })];

    for (idx, msg) in actions.iter().enumerate() {
        let frame = encode_frame(idx as u32 + 1, msg).expect("encode InventoryAction");
        let (_, decoded) = decode_frame::<ClientMsg>(&frame).expect("decode InventoryAction");
        assert_eq!(&decoded, msg);
    }

    let inv = InventoryView {
        bag_capacity: 120,
        warehouse_capacity: 200,
        stacks: vec![ItemStackEntry {
            item_def_id: "mat_future_celestial_jade".into(),
            count: 25,
            bound: false,
            container: ItemContainer::Warehouse,
        }],
        equip_uids: vec![(0x01u64 << 44) | 1],
        artifact_uids: vec![(0x02u64 << 44) | 2],
    };
    assert_eq!(inv.stack_count("mat_future_celestial_jade", Some(ItemContainer::Warehouse)), 25);
    assert_eq!(inv.stack_count("mat_future_celestial_jade", Some(ItemContainer::Bag)), 0);

    let feedback = ServerMsg::InventoryFeedback {
        summary: "已将 12 个仙材存入仙府仓库".into(),
        inventory: inv,
    };
    let frame = encode_frame(99, &feedback).expect("encode InventoryFeedback");
    let (_, decoded) = decode_frame::<ServerMsg>(&frame).expect("decode InventoryFeedback");
    assert_eq!(decoded, feedback);
}


#[test]
fn remember_account_token_messages_roundtrip() {
    let client_msgs = [
        ClientMsg::IssueRememberToken {
            device_label: "WebTab#1".into(),
        },
        ClientMsg::LoginWithRememberToken {
            username: "qingyun_01".into(),
            remember_token: format!("rem_{}", "a".repeat(64)),
            rotate: true,
        },
        ClientMsg::RevokeRememberToken {
            remember_token: format!("rem_{}", "b".repeat(64)),
        },
    ];
    for (idx, msg) in client_msgs.iter().enumerate() {
        let frame = encode_frame(idx as u32 + 1, msg).expect("encode remember ClientMsg");
        let (_, decoded) = decode_frame::<ClientMsg>(&frame).expect("decode remember ClientMsg");
        assert_eq!(&decoded, msg);
    }

    let server_msgs = [
        ServerMsg::RememberTokenIssued {
            username: "qingyun_01".into(),
            remember_token: format!("rem_{}", "c".repeat(64)),
            expires_at_ms: 1_800_000_000_000,
        },
        ServerMsg::RememberTokenRevoked { revoked: true },
    ];
    for (idx, msg) in server_msgs.iter().enumerate() {
        let frame = encode_frame(idx as u32 + 10, msg).expect("encode remember ServerMsg");
        let (_, decoded) = decode_frame::<ServerMsg>(&frame).expect("decode remember ServerMsg");
        assert_eq!(&decoded, msg);
    }
}
