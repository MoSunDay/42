//! Client-side integration tests for TODO 5:
//! - 3D 45° diagonal free formation (`5×3`) coordinate projection & "宠跟人走" zero-overlap verification
//! - Procedural ground formation aura rings (hero-only, never emitted for pets or `Balanced`)
//! - Platform-neutral `PartyPanelState` grid view, character-only stat previews & command builders
//! - World scene overhead party badges (`🚩 队长`, `跟随·N`), follower move guard & interaction menus

use game_client::{
    build_formation_grid_view, formation_world_pos, party_effect_visual,
    preview_party_effect_stats, AssetCatalog, BattleClientState, PartyPanelState, WasdDirection,
    WorldClientState,
};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleSide, BattleSnapshot, BattleUnitSnapshot, CharSnapshot, ClientMsg,
    CombatStats, EntitySummary, PartyCommand, PartyGoalTag, PartyInviteView, PartyMemberStatus,
    PartyMemberView, PartySnapshot, ServerMsg, UnitRef,
};

fn load_game_data() -> GameData {
    GameData::load_embedded().expect("load embedded game-data")
}

fn make_unit(
    side: BattleSide,
    slot: u8,
    name: &str,
    is_pet: bool,
    formation_pos: FormationPos,
    party_effect: PartyEffectKind,
) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        name: name.to_string(),
        is_pet,
        class_id: (!is_pet).then_some(ClassId::Tianjian),
        asset_id: if is_pet { "pet_linghu" } else { "hero_jianxiake" }.to_string(),
        hp: 2000, max_hp: 2000, mp: 600, max_mp: 600, rage: 20, max_rage: 100, shield: 0,
        alive: true, summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
        statuses: Vec::new(), formation_pos, party_effect,
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    }
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn sample_party_snapshot(in_battle: bool, member2_status: PartyMemberStatus) -> PartySnapshot {
    let specs = [
        (101, "队长青玄", ClassId::Tianjian, FormationPos::new(2, 0), PartyEffectKind::Offense, PartyMemberStatus::Leader),
        (102, "道友灵虚", ClassId::Lingxu, FormationPos::new(0, 1), PartyEffectKind::Speed, member2_status),
        (103, "道友济世", ClassId::Jishi, FormationPos::new(4, 1), PartyEffectKind::DamageReduction, PartyMemberStatus::Following),
        (104, "道友玄雷", ClassId::Xuanlei, FormationPos::new(1, 2), PartyEffectKind::Offense, PartyMemberStatus::Following),
        (105, "道友磐石", ClassId::Tianjian, FormationPos::new(3, 2), PartyEffectKind::Vitality, PartyMemberStatus::Following),
    ];
    PartySnapshot {
        party_id: 77,
        leader_char_id: 101,
        goal_tag: PartyGoalTag::FivePeaks,
        auto_approve: false,
        in_battle,
        members: specs
            .iter()
            .enumerate()
            .map(|(i, &(cid, name, cls, pos, eff, st))| PartyMemberView {
                char_id: cid,
                slot_idx: i as u8,
                name: name.to_string(),
                class_id: cls,
                hero_asset_id: "hero_jianxiake".to_string(),
                guild_id: Some(9),
                guild_name: Some("青云仙盟".to_string()),
                map_id: "M01".to_string(),
                pos_x: 10 + i as u16,
                pos_y: 10,
                status: st,
                formation_pos: pos,
                effect: eff,
                in_battle,
                is_npc: false,
                npc_id: None,
                rating_label: String::new(),
                pet_name: None,
                pet_archetype_id: None,
                affinity: 0,
            })
            .collect(),
        pending_applications: Vec::new(),
    }
}

#[test]
fn free_formation_3d_zero_overlap_pet_follow_and_hero_only_auras() {
    let data = load_game_data();
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");

    let team_a_positions = [
        FormationPos::new(2, 0),
        FormationPos::new(1, 1),
        FormationPos::new(3, 1),
        FormationPos::new(0, 2),
        FormationPos::new(4, 2),
    ];
    let team_a_effects = [
        PartyEffectKind::Offense,
        PartyEffectKind::DamageReduction,
        PartyEffectKind::Speed,
        PartyEffectKind::Vitality,
        PartyEffectKind::Balanced,
    ];
    let team_b_positions = [
        FormationPos::new(0, 0),
        FormationPos::new(2, 0),
        FormationPos::new(4, 0),
        FormationPos::new(1, 2),
        FormationPos::new(3, 2),
    ];
    let team_b_effects = [PartyEffectKind::Offense; 5]; // All 5 identical effects allowed

    let mut units = Vec::new();
    for slot in 0..5u8 {
        let pos_a = team_a_positions[slot as usize];
        units.push(make_unit(BattleSide::TeamA, slot, &format!("我方侠客{slot}"), false, pos_a, team_a_effects[slot as usize]));
        // Deliberately pass stale formation_pos on pet to assert strict "宠跟人走" from owner
        units.push(make_unit(BattleSide::TeamA, slot + 5, &format!("我方灵兽{slot}"), true, FormationPos::new(0, 0), PartyEffectKind::Balanced));
        let pos_b = team_b_positions[slot as usize];
        units.push(make_unit(BattleSide::TeamB, slot, &format!("敌方修士{slot}"), false, pos_b, team_b_effects[slot as usize]));
        units.push(make_unit(BattleSide::TeamB, slot + 5, &format!("敌方灵兽{slot}"), true, pos_b, PartyEffectKind::Balanced));
    }

    let snap = BattleSnapshot {
        battle_id: 9001,
        context: BattleContext::PvpWild {
            map_id: "M06".to_string(),
        },
        turn: 1,
        turn_deadline_secs: 99,
        units,
        seed: 42,
        encounter_summary: None,
    };

    let mut client = BattleClientState::new(
        data,
        catalog,
        UnitRef {
            side: BattleSide::TeamA,
            slot: 0,
        },
        ClassId::Tianjian,
    );
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    // Clear active_command_unit & selected_target so every non-balanced hero renders its effect aura ring
    client.active_command_unit = None;
    client.selected_target = None;

    // 1. Verify exact 3D placement & "宠跟人走" pairing
    let mut rendered_positions = Vec::new();
    for slot in 0..5u8 {
        let h_ref = UnitRef { side: BattleSide::TeamA, slot };
        let p_ref = UnitRef { side: BattleSide::TeamA, slot: slot + 5 };
        let (h_pos, h_yaw) = client.unit_world_pos(h_ref);
        let (p_pos, p_yaw) = client.unit_world_pos(p_ref);
        let (exp_h, _) = formation_world_pos(BattleSide::TeamA, team_a_positions[slot as usize], false);
        let (exp_p, _) = formation_world_pos(BattleSide::TeamA, team_a_positions[slot as usize], true);
        assert!(dist3(h_pos, exp_h) < 1e-4, "hero {slot} must stand on custom formation_pos");
        assert!(dist3(p_pos, exp_p) < 1e-4, "pet {slot} must strictly follow owner formation_pos");
        assert!((h_yaw - p_yaw).abs() < 1e-4);
        rendered_positions.push((h_ref, h_pos));
        rendered_positions.push((p_ref, p_pos));

        let hb_ref = UnitRef { side: BattleSide::TeamB, slot };
        let pb_ref = UnitRef { side: BattleSide::TeamB, slot: slot + 5 };
        rendered_positions.push((hb_ref, client.unit_world_pos(hb_ref).0));
        rendered_positions.push((pb_ref, client.unit_world_pos(pb_ref).0));
    }

    // 2. Zero 3D overlap across all 20 combatants (10 heroes + 10 pets)
    for i in 0..rendered_positions.len() {
        for j in (i + 1)..rendered_positions.len() {
            let d = dist3(rendered_positions[i].1, rendered_positions[j].1);
            assert!(
                d > 0.55,
                "3D overlap detected between {:?} and {:?}: dist={d:.3}",
                rendered_positions[i].0,
                rendered_positions[j].0
            );
        }
    }

    // 3. Procedural formation aura rings: emitted ONLY for alive non-Balanced heroes (4 on TeamA + 5 on TeamB = 9)
    let (_cam, draws) = client.build_25d_battle_draws(0.5);
    let effect_rings: Vec<_> = draws
        .iter()
        .filter(|d| d.asset_id == "__vfx_fx__:circle:bagua" && (d.scale - 0.74).abs() < 0.02)
        .collect();
    assert_eq!(
        effect_rings.len(),
        9,
        "expected exactly 9 party-effect rings (4 non-balanced TeamA + 5 Offense TeamB; 0 for Balanced & 0 for pets)"
    );
    assert!(party_effect_visual(PartyEffectKind::Balanced).is_none());
    for eff in [
        PartyEffectKind::Offense,
        PartyEffectKind::DamageReduction,
        PartyEffectKind::Speed,
        PartyEffectKind::Vitality,
    ] {
        assert!(party_effect_visual(eff).is_some());
    }
}

#[test]
fn party_panel_stat_preview_grid_view_and_commands() {
    let data = load_game_data();
    let base = CombatStats {
        hp: 2000,
        mp: 500,
        patk: 400,
        pdef: 300,
        matk: 350,
        mdef: 280,
        spd: 300,
        ..CombatStats::default()
    };

    let off = preview_party_effect_stats(&data, base, PartyEffectKind::Offense);
    assert_eq!((off.dmg_dealt_pct, off.dmg_taken_pct, off.final_hp, off.final_spd), (15, 15, 2000, 300));
    assert!(!off.applies_to_pets);

    let dr = preview_party_effect_stats(&data, base, PartyEffectKind::DamageReduction);
    assert_eq!((dr.dmg_dealt_pct, dr.dmg_taken_pct, dr.final_hp, dr.final_spd), (-15, -15, 2000, 300));

    let spd = preview_party_effect_stats(&data, base, PartyEffectKind::Speed);
    assert_eq!((spd.final_spd, spd.final_hp), (333, 1360));

    let vit = preview_party_effect_stats(&data, base, PartyEffectKind::Vitality);
    assert_eq!((vit.final_hp, vit.final_spd), (2900, 267));

    let bal = preview_party_effect_stats(&data, base, PartyEffectKind::Balanced);
    assert_eq!((bal.dmg_dealt_pct, bal.dmg_taken_pct, bal.final_hp, bal.final_spd), (0, 0, 2000, 300));

    let snap = sample_party_snapshot(false, PartyMemberStatus::Following);
    let cells = build_formation_grid_view(Some(&snap));
    assert_eq!(cells.len(), 15);
    assert_eq!(cells.iter().filter(|c| c.occupant.is_some()).count(), 5);
    assert_eq!(cells.iter().filter(|c| c.has_front_pet_anchor).count(), 5);

    let mut panel = PartyPanelState::new();
    panel.apply_server_msg(&ServerMsg::PartyInviteReceived(PartyInviteView {
        party_id: 77,
        leader_char_id: 101,
        leader_name: "队长青玄".to_string(),
        goal_tag: PartyGoalTag::FivePeaks,
        member_count: 1,
        max_size: 5,
    }));
    assert!(panel.pending_invite.is_some());
    panel.apply_server_msg(&ServerMsg::PartySnapshot(Some(snap)));
    assert!(panel.is_leader(101));
    assert!(!panel.is_leader(102));
    assert!(panel.is_following_leader(102));

    assert_eq!(
        PartyPanelState::cmd_apply_effect_to_all(PartyEffectKind::Offense),
        ClientMsg::Party(PartyCommand::ApplyEffectToAll {
            effect: PartyEffectKind::Offense
        })
    );
    assert_eq!(
        PartyPanelState::cmd_set_member_pos(102, FormationPos::new(4, 0)),
        ClientMsg::Party(PartyCommand::SetMemberPosition {
            member_char_id: 102,
            pos: FormationPos::new(4, 0),
        })
    );
}

#[test]
fn world_scene_party_overhead_badges_follower_move_guard_and_menu() {
    let data = load_game_data();
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut world = WorldClientState::new(data, catalog);

    let self_char = CharSnapshot {
        char_id: 102, name: "道友灵虚".to_string(), class_id: ClassId::Lingxu,
        sect_chosen: true,
        hero_asset_id: "hero_lingxugong".to_string(), map_id: "M01".to_string(),
        appearance: Default::default(),
        pos_x: 11, pos_y: 10, silver: 50_000, spirit_anchor_jades: 1,
        guild_id: Some(9), guild_name: Some("青云仙盟".to_string()),
        stats: CombatStats { hp: 2000, mp: 600, patk: 300, pdef: 280, matk: 320, mdef: 290, spd: 350, ..CombatStats::default() },
        skill_points_total: 6, unlocked_skills: Vec::new(), talents: Vec::new(),
        equipment: Vec::new(), gems: Vec::new(), artifacts: Vec::new(),
        pets: Vec::new(), medicines: Vec::new(), daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
        burn_renewal_elixirs: 0, crafting_materials: Vec::new(),
        pet_upgrade_pills: 0, pet_skill_books: Vec::new(),
        inventory: Default::default(),
    };
    world.apply_server_msg(ServerMsg::CharSnapshot(Box::new(self_char)));
    world.apply_server_msg(ServerMsg::MapEntered {
        map_id: "M01".to_string(), is_pvp: false, owner_guild_id: None, owner_guild_name: None,
        entities: vec![
            EntitySummary {
                char_id: 101, name: "队长青玄".to_string(), class_id: ClassId::Tianjian,
                sect_chosen: true,
                hero_asset_id: "hero_jianxiake".to_string(), guild_id: Some(9),
                appearance: Default::default(),
                guild_name: Some("青云仙盟".to_string()), is_map_owner_guild: false,
                pos_x: 10, pos_y: 10, has_potential_aura: false, in_battle: false,
                party_id: Some(77), is_party_leader: true, party_follow_index: None,
                equipped_appearances: Vec::new(),
            },
            EntitySummary {
                char_id: 205, name: "散修无极".to_string(), class_id: ClassId::Xuanlei,
                sect_chosen: true,
                hero_asset_id: "hero_xuanlei".to_string(), guild_id: None, guild_name: None,
                appearance: Default::default(),
                is_map_owner_guild: false, pos_x: 14, pos_y: 10, has_potential_aura: false,
                in_battle: false, party_id: None, is_party_leader: false, party_follow_index: None,
                equipped_appearances: Vec::new(),
            },
        ],
    });

    // Apply party snapshot where self (102) is actively following leader (101)
    world.apply_server_msg(ServerMsg::PartySnapshot(Some(sample_party_snapshot(
        false,
        PartyMemberStatus::Following,
    ))));
    assert!(world.is_following_party_leader());

    // Overhead tags show leader flag and follower index
    let tags = world.overhead_tags();
    let leader_tag = tags.iter().find(|t| t.char_id == 101).expect("leader tag");
    assert!(leader_tag.is_party_leader);
    assert_eq!(leader_tag.party_badge.as_deref(), Some("🚩 队长"));
    let self_tag = tags.iter().find(|t| t.char_id == 102).expect("self tag");
    assert_eq!(self_tag.party_follow_index, Some(1));
    assert_eq!(self_tag.party_badge.as_deref(), Some("跟随·1"));

    // While actively following, direct WASD / click movement is cleanly intercepted with friendly hint
    assert!(world.step_wasd(WasdDirection::Right).is_none());
    assert!(world.notice_log.iter().any(|n| n.contains("暂离")));

    // Once Away ("暂离"), free movement resumes immediately
    world.apply_server_msg(ServerMsg::PartySnapshot(Some(sample_party_snapshot(
        false,
        PartyMemberStatus::Away,
    ))));
    assert!(!world.is_following_party_leader());
    assert!(world.step_wasd(WasdDirection::Right).is_some());

    // Leaving party enables applying to leader's party and inviting solo peers
    world.apply_server_msg(ServerMsg::PartySnapshot(None));
    let menu_leader = world.click_player(101).expect("leader menu");
    assert!(menu_leader.can_apply_party);
    assert!(!menu_leader.can_invite_party);
    let menu_solo = world.click_player(205).expect("solo menu");
    assert!(menu_solo.can_invite_party);
    assert!(!menu_solo.can_apply_party);
}
