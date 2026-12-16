//! Pure-functional integration gate verifying all 4 battle UX requirements:
//! 1. Downed revivable characters can still select spells, artifacts, summons & actions.
//! 2. Command rail hides immediately after turn command submission until the turn finishes.
//! 3. Enemy units never display HP bars (only nameplates + optional capture/status pills).
//! 4. Hovering spells & artifacts displays rich Chinese tooltips immediately.

use game_client::battle_scene::{BattleClientState, CommandTab};
use game_client::ui::battle_plates::compute_battle_plate_layouts;
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::ui_battle_rail::{show_battle_rust_hud_with_assets, BattleRailUiState};
use game_client::ui::ui_battle_tooltip::{
    build_artifact_tooltip_model, build_skill_tooltip_model, describe_artifact_effect,
};
use game_client::AssetCatalog;
use game_data::{ClassId, GameData, Grade, PetRole};
use shared_proto::{
    ArtifactSlotSnapshot, BattleContext, BattleEvent, BattleSide, BattleSnapshot,
    BattleUnitSnapshot, ClientMsg, CombatStats, DeathExitPolicy, ItemContainer,
    PetRatingBreakdown, PetSnapshot, ServerMsg, StatusEffectView, TurnCommand, UnitRef,
};

fn unit(
    side: BattleSide,
    slot: u8,
    is_pet: bool,
    name: &str,
    class_id: Option<ClassId>,
    alive: bool,
) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: UnitRef { side, slot },
        is_pet,
        name: name.into(),
        class_id,
        asset_id: if is_pet { "pet_paopao".into() } else { "hero_jianxiake".into() },
        hp: if alive { 2200 } else { 0 },
        max_hp: 2500,
        mp: 900,
        max_mp: 1000,
        rage: if is_pet { 0 } else { 150 },
        max_rage: if is_pet { 0 } else { 150 },
        shield: 0,
        alive,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: Default::default(),
        party_effect: Default::default(),
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None,
        role_tag: None,
        linked_group: None,
        death_policy: if is_pet {
            DeathExitPolicy::ExitOnDeath
        } else {
            DeathExitPolicy::StayCorpse
        },
    }
}

fn make_client(self_alive: bool, with_pet: bool) -> (AssetCatalog, BattleClientState) {
    let data = GameData::load_embedded().expect("embedded GameData");
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let mut battle = BattleClientState::new(data, catalog.clone(), self_ref, ClassId::Xuanlei);
    battle.set_equipped_artifacts(vec![
        ArtifactSlotSnapshot {
            item_id: 1,
            item_def_id: "art_taiqing_vase".into(),
            artifact_id: "art_taiqing_vase".into(),
            grade: Grade::Jia,
            charges: 10,
            max_charges: 30,
            equipped_slot: Some(0),
            tradable: true,
            container: ItemContainer::Equipped,
        },
        ArtifactSlotSnapshot {
            item_id: 2,
            item_def_id: "art_suohun_bell".into(),
            artifact_id: "art_suohun_bell".into(),
            grade: Grade::Yi,
            charges: 8,
            max_charges: 30,
            equipped_slot: Some(1),
            tradable: true,
            container: ItemContainer::Equipped,
        },
    ]);
    battle.pet_roster = vec![PetSnapshot {
        pet_id: 701,
        archetype_id: "pet_jiuwei_fox".into(),
        name: "九尾灵狐".into(),
        role: PetRole::MagicFinisher,
        grade: Grade::Yi,
        aptitude: 1450,
        traits: vec![],
        skills: vec![],
        rating_score: 260,
        rating_breakdown: PetRatingBreakdown::default(),
        generation: 1,
        burn_active: false,
        burn_war_epoch: None,
        stats: CombatStats {
            hp: 1800, mp: 800, patk: 260, pdef: 220, matk: 520, mdef: 260, spd: 340,
            crit_pct: 6, seal_hit_pct: 0, seal_resist_pct: 0, heal_pct: 0,
        },
        loadout_slot: Some(0),
        tradable: true,
    }];

    let mut units = vec![
        unit(BattleSide::TeamA, 0, false, "倒地主角", Some(ClassId::Xuanlei), self_alive),
        unit(BattleSide::TeamA, 1, false, "济世队友", Some(ClassId::Jishi), true),
        unit(BattleSide::TeamB, 0, false, "敌方剑客", Some(ClassId::Tianjian), true),
    ];
    if with_pet {
        units.push(unit(BattleSide::TeamA, 5, true, "云灵团", None, true));
    }
    battle.apply_server_msg(ServerMsg::BattleStart(BattleSnapshot {
        battle_id: 777,
        turn: 1,
        seed: 777,
        turn_deadline_secs: 99,
        context: BattleContext::PveActivity { activity_id: "dao_sparring".into(), stage: 1 },
        units,
        encounter_summary: None,
    }));
    (catalog, battle)
}

#[test]
fn rule1_downed_hero_can_select_skills_artifacts_summons_and_submit() {
    let (_catalog, mut battle) = make_client(false, false);

    let skills = battle.skill_buttons();
    assert!(!skills.is_empty());
    assert!(skills.iter().all(|s| s.enabled), "downed StayCorpse hero must be able to pick all affordable skills");

    let arts = battle.artifact_dock_buttons();
    assert_eq!(arts.len(), 2);
    assert!(arts.iter().all(|a| a.enabled), "downed StayCorpse hero must be able to pick equipped artifacts");

    let pets = battle.pet_summon_buttons();
    assert_eq!(pets.len(), 1);
    assert!(pets[0].enabled, "downed StayCorpse hero must be able to pick summon pet");

    assert!(
        battle.controllable_units().contains(&battle.self_unit_ref),
        "controllable_units must include downed revivable hero"
    );

    let msg = battle
        .submit_command(
            TurnCommand::UseSkill {
                skill_id: skills[0].skill_id.clone(),
                target: UnitRef { side: BattleSide::TeamB, slot: 0 },
            },
            None,
        )
        .expect("downed hero command submission must succeed");
    assert!(matches!(msg, ClientMsg::SubmitTurnCommand { turn: 1, .. }));
}

#[test]
fn rule2_command_rail_hides_after_submission_and_returns_next_turn() {
    let (catalog, mut battle) = make_client(true, false);
    let mut host = EguiHostState::new();
    let mut rail = BattleRailUiState::default();
    let mut outbound = Vec::new();
    let rail_id = egui::Id::new("mh_battle_rail");
    let rail_visible = |h: &EguiHostState| -> bool {
        h.ctx.memory(|m| m.areas().visible_layer_ids().iter().any(|l| l.id == rail_id))
    };

    // Frame 1: turn 1 idle -> rail visible
    let mut out1 = host.run_frame(1280, 720, 1.0, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, Some(&catalog), None, None, &mut outbound);
    });
    out1.textures_delta.clear();
    assert!(rail_visible(&host), "command rail must be visible before submitting");

    // Submit turn 1 command -> rail MUST hide immediately while waiting for turn end!
    let msg = battle.submit_command(TurnCommand::Defend, None).unwrap();
    outbound.push(msg);
    let mut out2 = host.run_frame(1280, 720, 1.1, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, Some(&catalog), None, None, &mut outbound);
    });
    out2.textures_delta.clear();
    assert!(!rail_visible(&host), "command rail MUST hide after submitting commands");

    // Turn 1 resolution arrives and plays -> rail stays hidden
    let mut next_snap = battle.snapshot.clone().unwrap();
    next_snap.turn = 2;
    battle.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 777,
        turn: 1,
        events: vec![
            BattleEvent::TurnStarted { turn: 1 },
            BattleEvent::UnitDefended { unit: battle.self_unit_ref },
            BattleEvent::TurnEnded { turn: 1 },
        ],
        snapshot: next_snap,
    });
    let mut out3 = host.run_frame(1280, 720, 1.2, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, Some(&catalog), None, None, &mut outbound);
    });
    out3.textures_delta.clear();
    assert!(!rail_visible(&host), "command rail MUST stay hidden during turn playback");

    // Advance until turn 1 playback finishes & turn 2 snapshot commits -> rail returns!
    for _ in 0..80 {
        battle.tick(0.1);
    }
    assert_eq!(battle.snapshot.as_ref().unwrap().turn, 2);
    let mut out4 = host.run_frame(1280, 720, 2.0, |ui, _, _| {
        show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, Some(&catalog), None, None, &mut outbound);
    });
    out4.textures_delta.clear();
    assert!(rail_visible(&host), "command rail MUST reappear once Turn 2 begins");
}

#[test]
fn rule3_enemy_units_never_display_hp_bars_even_with_status_effects() {
    let (_catalog, mut battle) = make_client(true, true);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));

    // Plain enemy: no HP bar, no MP bar, no overhead bar box at all
    let layouts = compute_battle_plate_layouts(&battle, screen, None, 0.0);
    let enemy = layouts.iter().find(|l| !l.is_ally).expect("enemy layout");
    assert!(!enemy.show_hp_bar);
    assert!(!enemy.show_mp_bar);
    assert!(!enemy.has_overhead_plate);
    assert_eq!(enemy.bar_rect, egui::Rect::NOTHING);

    // Allies still show both HP and MP bars
    for ally in layouts.iter().filter(|l| l.is_ally) {
        assert!(ally.show_hp_bar && ally.show_mp_bar && ally.has_overhead_plate);
    }

    // Enemy afflicted with a status chip: overhead status pill appears, STILL NO HP bar!
    if let Some(snap) = battle.snapshot.as_mut() {
        if let Some(en) = snap.units.iter_mut().find(|u| u.unit_ref.side == BattleSide::TeamB) {
            en.statuses.push(StatusEffectView { key: "seal_magic".into(), remaining_turns: 2, value: 0 });
        }
    }
    let layouts_status = compute_battle_plate_layouts(&battle, screen, None, 0.0);
    let enemy_st = layouts_status.iter().find(|l| !l.is_ally).expect("enemy status layout");
    assert!(!enemy_st.show_hp_bar, "enemy with status must STILL not display HP bar");
    assert!(!enemy_st.show_mp_bar);
    assert!(enemy_st.has_overhead_plate, "enemy with status keeps compact status pill");
    assert!(enemy_st.bar_rect.height() < 18.0);
}

#[test]
fn rule4_all_artifacts_and_skills_render_instant_hover_tooltips() {
    // 4a. Pure model check for all 24 canonical artifacts & downed/disabled descriptions
    let data = GameData::load_embedded().expect("embedded GameData");
    assert_eq!(data.artifacts.artifacts.len(), 24);
    for spec in &data.artifacts.artifacts {
        let desc = describe_artifact_effect(spec);
        assert!(!desc.is_empty() && !desc.contains("MajorTactic") && !desc.contains("effect_key"),
            "artifact {} produced invalid tooltip: {desc}", spec.id);
    }

    let (catalog, mut battle) = make_client(false, false);
    let sk = &battle.skill_buttons()[0];
    let sk_tip = build_skill_tooltip_model(sk, true);
    assert!(!sk_tip.description.is_empty());
    assert!(sk_tip.footer_note.contains("倒地预选"));

    let art = &battle.artifact_dock_buttons()[0];
    let art_tip = build_artifact_tooltip_model(art, battle.data.artifact(&art.artifact_id), true);
    assert!(art_tip.tactic_role.contains("全体净化"));
    assert!(art_tip.effect_desc.contains("恢复 15% 最大气血"));
    assert!(art_tip.footer_note.contains("倒地预选"));

    // 4b. Live headless egui pointer-hover over Skill drawer & Artifact drawer emits Tooltip layer!
    let mut host = EguiHostState::new();
    let mut outbound = Vec::new();

    let mut clock = 1.0_f64;
    for tab in [CommandTab::Skills, CommandTab::Artifacts] {
        let mut rail = BattleRailUiState {
            drawer_open: true,
            drawer_tab: tab,
            last_turn_seen: 1,
            ..Default::default()
        };
        // Move pointer away first so previous tab tooltip clears cleanly
        host.push_pointer_move(10.0, 10.0);
        for _ in 0..2 {
            clock += 0.03;
            let mut out_a = host.run_frame(1280, 720, clock, |ui, _, _| {
                show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, Some(&catalog), None, None, &mut outbound);
            });
            out_a.textures_delta.clear();
        }

        let drawer_rect = host
            .ctx
            .memory(|m| m.area_rect(egui::Id::new("mh_battle_drawer")))
            .expect("drawer window rect must exist");
        // Move pointer directly onto the first card inside the drawer (over icon/text area)
        let card_pos = egui::pos2(drawer_rect.min.x + 95.0, drawer_rect.min.y + 66.0);
        host.push_pointer_move(card_pos.x, card_pos.y);

        // Two frames (pointer enters -> Tooltip::for_widget renders immediately without 0.5s delay!)
        let mut saw_tooltip_layer = false;
        for _ in 0..2 {
            clock += 0.03;
            let mut out = host.run_frame(1280, 720, clock, |ui, _, _| {
                show_battle_rust_hud_with_assets(ui.ctx(), &mut battle, &mut rail, |_, _, _| None, Some(&catalog), None, None, &mut outbound);
            });
            out.textures_delta.clear();
            if host
                .ctx
                .memory(|m| m.areas().visible_layer_ids().iter().any(|l| l.order == egui::Order::Tooltip))
            {
                saw_tooltip_layer = true;
            }
        }
        assert!(saw_tooltip_layer, "hovering {tab:?} card at {card_pos:?} inside {drawer_rect:?} must immediately show Tooltip layer");
    }
}
