use game_client::ui::life_state::{
    apply_life_server_msg, format_respec_cooldown, tick_life_toasts, LifeClientState,
};
use game_client::ui::ui_life_hud::{show_life_vigor_hud, show_vigor_floating_toasts};
use game_client::ui::ui_life_profession_modal::show_life_profession_modal;
use shared_proto::{
    ClientMsg, LifeProfileView, LifeServerEvent, ServerMsg, WireLifeRankBadge, WireLifeSkillKind,
};

fn run_egui_frame(ctx: &egui::Context, draw: impl FnMut(&egui::Context)) -> usize {
    let mut draw = draw;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| draw(ui.ctx()));
    out.textures_delta.clear();
    out.shapes.len()
}

#[test]
fn life_vigor_hud_toasts_and_profession_modal_render_cleanly_in_egui() {
    let ctx = egui::Context::default();
    let mut state = LifeClientState::default();
    let mut outbound: Vec<ClientMsg> = Vec::new();

    // 1. Apply win & loss VigorChanged events -> spawn floating +/- toasts.
    apply_life_server_msg(
        &mut state,
        &ServerMsg::Life(LifeServerEvent::VigorChanged {
            delta: 45,
            current_vigor: 165,
            max_vigor: 1000,
            reason: "野外PVP获胜".into(),
            capped_at_max: false,
        }),
    );
    apply_life_server_msg(
        &mut state,
        &ServerMsg::Life(LifeServerEvent::VigorChanged {
            delta: -25,
            current_vigor: 140,
            max_vigor: 1000,
            reason: "六爻秘境战败".into(),
            capped_at_max: false,
        }),
    );
    assert_eq!(state.profile.current_vigor, 140);
    assert_eq!(state.toasts.len(), 2);

    // Render HUD + World floating toasts + First-time 4-card Profession Modal.
    state.profession_modal_open = true;
    let shapes_unlearned = run_egui_frame(&ctx, |c| {
        show_life_vigor_hud(c, &mut state, &mut outbound);
        show_vigor_floating_toasts(c, &state, false);
        show_life_profession_modal(c, &mut state, 150_000, 1_700_000_000_000, &mut outbound);
    });
    assert!(shapes_unlearned > 0);

    // 2. Apply learned profession snapshot with active cooldown + render Respec view & Battle toasts.
    let now = 1_700_000_000_000_i64;
    let ready_at = now + 3 * 86_400_000 + 7_200_000;
    let (ready_now, cd_txt) = format_respec_cooldown(Some(ready_at), now);
    assert!(!ready_now);
    assert!(cd_txt.contains("3 天"));
    assert!(format_respec_cooldown(Some(ready_at), ready_at + 1).0);

    apply_life_server_msg(
        &mut state,
        &ServerMsg::Life(LifeServerEvent::ProfileSnapshot(LifeProfileView {
            profession: Some(WireLifeSkillKind::EquipForge),
            current_vigor: 420,
            max_vigor: 1000,
            daily_vigor_gained: 120,
            daily_talisman_used: 1,
            daily_talisman_limit: 5,
            season_score: 2_400,
            lifetime_score: 5_000,
            total_crafts: 32,
            current_rank: Some(1),
            best_rank: Some(1),
            bonus_bps: 1_500,
            badge: WireLifeRankBadge::GoldSovereign,
            respec_ready_at_ms: Some(ready_at),
            active_rank_epoch: Some(1),
            active_rank_score: 4_000,
            live_cycle_rank: Some(2),
        })),
    );
    let shapes_learned = run_egui_frame(&ctx, |c| {
        show_life_vigor_hud(c, &mut state, &mut outbound);
        show_vigor_floating_toasts(c, &state, true);
        show_life_profession_modal(c, &mut state, 150_000, now, &mut outbound);
    });
    assert!(shapes_learned > 0);

    // 3. Tick toasts past duration -> pruned cleanly to zero.
    for _ in 0..20 {
        tick_life_toasts(&mut state, 0.2);
    }
    assert!(state.toasts.is_empty());
}
