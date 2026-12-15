use game_client::ui::npc_bond::{
    apply_npc_bond_server_msg, show_npc_bond_modal, show_npc_roster_window, NpcBondUiState,
    NpcModalAction, NpcRosterAction,
};
use game_client::ui::ui_skin::UiSkinCache;
use game_data::{ChallengeStar, ClassId, GameData, NpcPersonality};
use shared_proto::{
    NpcBondServerMsg, NpcBondSummaryView, NpcEventChoiceView, NpcRandomEventView, ServerMsg,
};

#[test]
fn npc_bond_modal_with_pk_event_and_63_npc_roster_render_and_reduce_cleanly() {
    let data = GameData::load_embedded().unwrap();
    let mut state = NpcBondUiState::new();
    let mut outbound = Vec::new();

    // Reduce RosterSync
    let sync = ServerMsg::NpcBond(NpcBondServerMsg::RosterSync {
        day_key: 20261215,
        talked_today_count: 2,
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
            party_battles: 3,
        }],
    });
    assert!(apply_npc_bond_server_msg(&mut state, &sync));
    assert_eq!(state.talks_today_pair(), (2, 10));
    assert_eq!(state.player_rating_label, "丙");

    // Open NPC modal & simulate rolling a PK random event
    state.open_npc("npc_m01_forge_master", &mut outbound);
    assert!(state.modal_open);
    let pk_msg = ServerMsg::NpcBond(NpcBondServerMsg::TalkOutcome {
        npc_id: "npc_m01_forge_master".into(),
        dialogue_line: "炉火正旺！".into(),
        affinity_delta: 15,
        new_affinity: 180,
        stage_label: "友善相交".into(),
        talked_today_count: 3,
        daily_talk_limit: 10,
        already_talked_today: false,
        limit_reached: false,
        event: Some(NpcRandomEventView {
            event_id: 77,
            npc_id: "npc_m01_forge_master".into(),
            event_kind: "pk_challenge".into(),
            title: "突发切磋 · 以武会友 (PK)".into(),
            prompt: "锻造铁匠携赤炉镇岳向你发起切磋！".into(),
            choices: vec![
                NpcEventChoiceView { choice_idx: 1, label: "应战切磋 (进入 PK 实战)".into() },
                NpcEventChoiceView { choice_idx: 0, label: "婉言谢绝".into() },
            ],
            resolved: false,
        }),
    });
    assert!(apply_npc_bond_server_msg(&mut state, &pk_msg));
    assert!(state.active_event.is_some());

    // Render NPC Bond Modal & 63-NPC Roster headlessly
    let ctx = egui::Context::default();
    let mut defs = egui::FontDefinitions::default();
    let prop = defs.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    defs.families.insert(egui::FontFamily::Name("numeric".into()), prop.clone());
    defs.families.insert(egui::FontFamily::Name("calligraphy".into()), prop);
    ctx.set_fonts(defs);
    let mut skin = UiSkinCache::new();
    let mut modal_actions: Vec<NpcModalAction> = Vec::new();
    let mut roster_actions: Vec<NpcRosterAction> = Vec::new();

    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0))),
        ..Default::default()
    };
    let mut out1 = ctx.run_ui(raw.clone(), |ui| {
        show_npc_bond_modal(
            ui.ctx(),
            &mut state,
            &data,
            "M01",
            None,
            &mut skin,
            &mut outbound,
            &mut modal_actions,
        );
    });
    assert!(!out1.shapes.is_empty());
    out1.textures_delta.clear();

    state.open_roster(&mut outbound);
    let mut out2 = ctx.run_ui(raw, |ui| {
        show_npc_roster_window(
            ui.ctx(),
            &mut state,
            &data,
            None,
            &mut skin,
            &mut outbound,
            &mut roster_actions,
        );
    });
    assert!(!out2.shapes.is_empty());
    out2.textures_delta.clear();
}
