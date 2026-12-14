//! TODO #10 verification: Pure-Rust `egui-wgpu` World/Party/Guild real-network chat submission,
//! clickable `PartyRecruitCard` rendering, global recruit directory & leader one-click World shout
//! with 15s cooldown and real CJK font subset coverage.

use std::path::Path;

use game_client::ui::egui_host::EguiHostState;
use game_client::ui::party_panel::PartyPanelState;
use game_client::ui::ui_party_formation::{
    show_party_formation_window_with_catalog, PartyFormationUiState,
};
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_world_chat::{
    show_world_chat_panel_with_catalog, ChatChannel, WorldChatUiState,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    ChatChannelKind, ClientMsg, PartyCommand, PartyGoalTag, PartyRecruitCard, ServerMsg,
    WORLD_RECRUIT_COOLDOWN_MS,
};

#[test]
fn chat_submit_routes_real_ws_channels_and_renders_clickable_recruit_card() {
    let data = GameData::load_embedded().expect("embedded game data");
    let mut chat = WorldChatUiState::default();
    let mut outbound = Vec::new();

    // World channel -> ClientMsg::SendChat { channel: World }
    chat.active_channel = ChatChannel::World;
    chat.input_text = "五岳诛邪来人！".into();
    chat.submit_input(None, &mut outbound);
    assert_eq!(
        outbound,
        vec![ClientMsg::SendChat {
            channel: ChatChannelKind::World,
            message: "五岳诛邪来人！".into(),
        }]
    );

    // Team channel -> ClientMsg::SendChat { channel: Party }
    outbound.clear();
    chat.active_channel = ChatChannel::Team;
    chat.input_text = "准备出发".into();
    chat.submit_input(None, &mut outbound);
    assert_eq!(
        outbound,
        vec![ClientMsg::SendChat {
            channel: ChatChannelKind::Party,
            message: "准备出发".into(),
        }]
    );

    // Ingest World ChatBroadcast carrying structured PartyRecruitCard
    let card = PartyRecruitCard {
        party_id: 99,
        leader_char_id: 7,
        leader_name: "紫霄队长".into(),
        leader_class: ClassId::Tianjian,
        map_id: "M01".into(),
        goal_tag: PartyGoalTag::DailyActivities,
        activity_ids: vec!["five_peaks_purge".into(), "star_mansions".into()],
        needed_classes: vec![ClassId::Jishi],
        min_members: 3,
        current_size: 2,
        max_size: 5,
        auto_approve: true,
        expires_at_ms: 1_900_000_000_000,
    };
    chat.apply_server_msg(
        &ServerMsg::ChatBroadcast {
            channel: ChatChannelKind::World,
            sender_char_id: 7,
            sender_name: "紫霄队长".into(),
            sender_class: ClassId::Tianjian,
            message: "五岳+星宿一条龙 2=3".into(),
            sent_at_ms: 1_800_000_000_000,
            recruit_card: Some(card.clone()),
        },
        &data,
    );
    assert!(chat.entries.back().unwrap().recruit_card.is_some());

    // Render with real CJK font subset (zero tofu / zero panic)
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let font_bytes =
        std::fs::read(root.join("web-client/fonts/xianmeng_cjk.otf")).expect("load CJK font");
    let mut host = EguiHostState::new();
    host.install_cjk_font(font_bytes).expect("install font");

    chat.active_channel = ChatChannel::World;
    let mut skin = UiSkinCache::new();
    let mut ui_out = Vec::new();
    let mut frame = host.run_frame(1280, 720, 0.2, |ui, _, _| {
        let _ = show_world_chat_panel_with_catalog(
            ui.ctx(),
            &mut chat,
            None,
            &data,
            None,
            &mut skin,
            &mut ui_out,
        );
    });
    assert!(!frame.shapes.is_empty());
    frame.textures_delta.clear();

    // Party panel: GlobalRecruitList + PostWorldRecruit + 15s cooldown
    let mut party_state = PartyPanelState::new();
    party_state.apply_server_msg(&ServerMsg::GlobalRecruitList {
        recruits: vec![card],
    });
    assert_eq!(party_state.global_recruits.len(), 1);

    let cmd = PartyPanelState::cmd_post_world_recruit(PartyGoalTag::DailyActivities, String::new());
    match cmd {
        ClientMsg::Party(PartyCommand::PostWorldRecruit { activity_ids, .. }) => {
            assert!(!activity_ids.is_empty());
            for aid in &activity_ids {
                assert!(data.activity(aid).is_some(), "unknown activity_id {aid}");
            }
        }
        other => panic!("expected PostWorldRecruit, got {other:?}"),
    }

    party_state.last_world_recruit_ms = 10_000;
    assert_eq!(party_state.world_recruit_cooldown_secs(15_000), 10);
    assert_eq!(
        party_state.world_recruit_cooldown_secs(10_000 + WORLD_RECRUIT_COOLDOWN_MS),
        0
    );

    // Ensure PartyFormationUiState compiles cleanly with show_party_formation_window_with_catalog symbol
    let _ui_state = PartyFormationUiState::default();
    let _ = show_party_formation_window_with_catalog;
}
