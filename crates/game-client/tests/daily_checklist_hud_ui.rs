//! Pure-Rust unit & `egui 0.36` UI tests for the Daily Activity Control Checklist (`日常清单`)
//! anchored beneath the top-left character avatar frame, plus regression checks for removing
//! the redundant top-left Life Skill HUD area while keeping the `百艺` dock entry.

use game_client::catalog::AssetCatalog;
use game_client::ui::daily_checklist::{
    build_daily_checklist, build_daily_quick_action, render_daily_checklist_entry,
    show_daily_checklist_window, DailyChecklistFilter,
};
use game_client::ui::guide::{rotate_guide_anchor_frame, snapshot_ui_anchors};
use game_client::ui::ui_skin::UiSkinCache;
use game_client::ui::ui_world_hud::{show_world_rust_hud_full, WorldHudContext, WorldHudUiState};
use game_data::{ClassId, DialogueChallengeKind, GameData};
use shared_proto::{
    ActivityCommand, ChallengeTierCommand, CharSnapshot, ClientMsg, CombatStats, DailyQuotaEntry,
    HeroAppearance,
};

fn sample_char(quotas: Vec<DailyQuotaEntry>) -> CharSnapshot {
    CharSnapshot {
        char_id: 9001,
        name: "问道日常测试号".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: HeroAppearance::default(),
        unlocked_skills: vec![],
        skill_points_total: 6,
        talents: vec![],
        stats: CombatStats {
            hp: 2600,
            mp: 900,
            patk: 850,
            pdef: 520,
            matk: 300,
            mdef: 460,
            spd: 420,
            crit_pct: 12,
            seal_hit_pct: 0,
            seal_resist_pct: 8,
            ..CombatStats::default()
        },
        map_id: "M01".into(),
        pos_x: 12,
        pos_y: 12,
        silver: 88_000,
        guild_id: None,
        guild_name: None,
        equipment: vec![],
        artifacts: vec![],
        pets: vec![],
        gems: vec![],
        medicines: vec![],
        spirit_anchor_jades: 1,
        burn_renewal_elixirs: 0,
        crafting_materials: vec![],
        pet_upgrade_pills: 0,
        pet_skill_books: vec![],
        inventory: Default::default(),
        daily_quotas: quotas,
        forge_sacrifice: Default::default(),
    }
}

fn run_egui(ctx: &egui::Context, mut draw: impl FnMut(&egui::Context)) -> usize {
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
fn daily_checklist_model_tracks_unfinished_first_and_computes_exact_quotas() {
    let data = GameData::load_embedded().unwrap();

    // 1. Fresh day: all 7 activities unfinished.
    let fresh = build_daily_checklist(&data, &sample_char(vec![]));
    assert_eq!(fresh.total_activities, 7);
    assert_eq!(fresh.pending_activities, 7);
    assert_eq!(fresh.completed_activities, 0);
    assert!(fresh.rows.iter().all(|r| !r.is_done && r.remaining_today == r.daily_limit));

    // 2. Partial day (authoritative server contract: banked_charges == total usable remaining):
    //    - 2 completed (banked_charges=0)
    //    - 1 partially used (star_mansions: 1/3 used, banked_charges=2, extra_banked=0)
    //    - 1 banked carryover (taixu_labyrinth: 1/1 used today, 1 extra banked still usable!)
    //    - 3 untouched
    let partial = build_daily_checklist(
        &data,
        &sample_char(vec![
            DailyQuotaEntry {
                activity_id: "dao_sparring".into(),
                used_today: 2,
                daily_limit: 2,
                banked_charges: 0,
            },
            DailyQuotaEntry {
                activity_id: "five_peaks_purge".into(),
                used_today: 1,
                daily_limit: 1,
                banked_charges: 0,
            },
            DailyQuotaEntry {
                activity_id: "star_mansions".into(),
                used_today: 1,
                daily_limit: 3,
                banked_charges: 2,
            },
            DailyQuotaEntry {
                activity_id: "taixu_labyrinth".into(),
                used_today: 1,
                daily_limit: 1,
                banked_charges: 1,
            },
        ]),
    );
    assert_eq!(partial.pending_activities, 5);
    assert_eq!(partial.completed_activities, 2);
    // Unfinished activities strictly precede completed ones.
    assert!(partial.rows[..5].iter().all(|r| !r.is_done));
    assert!(partial.rows[5..].iter().all(|r| r.is_done));
    let star = partial
        .rows
        .iter()
        .find(|r| r.activity_id == "star_mansions")
        .unwrap();
    assert_eq!(star.remaining_today, 2);
    assert_eq!(star.extra_banked, 0);
    let taixu = partial
        .rows
        .iter()
        .find(|r| r.activity_id == "taixu_labyrinth")
        .unwrap();
    assert!(!taixu.is_done, "taixu with 1 banked charge remaining must stay pending");
    assert_eq!(taixu.remaining_today, 1);
    assert_eq!(taixu.extra_banked, 1);

    // 3. Quick actions resolve OpenDialogue on allowed map, StartSpiritConvoy on PVP map, EnterMap otherwise.
    let (lbl_m01, msg_m01) = build_daily_quick_action(star, "M01");
    assert!(lbl_m01.contains("M02"));
    assert!(matches!(msg_m01, ClientMsg::EnterMap { ref map_id } if map_id == "M02"));

    let (lbl_m02, msg_m02) = build_daily_quick_action(star, "M02");
    assert_eq!(lbl_m02, "前往挑战");
    assert!(matches!(
        msg_m02,
        ClientMsg::ChallengeTier(ChallengeTierCommand::OpenDialogue {
            kind: DialogueChallengeKind::StarMansion,
            ..
        })
    ));

    let convoy = partial
        .rows
        .iter()
        .find(|r| r.activity_id == "spirit_convoy")
        .unwrap();
    let (lbl_convoy, msg_convoy) = build_daily_quick_action(convoy, "M06");
    assert_eq!(lbl_convoy, "开启护航");
    assert!(matches!(
        msg_convoy,
        ClientMsg::Activity(ActivityCommand::StartSpiritConvoy { ref map_id }) if map_id == "M06"
    ));
}

#[test]
fn world_hud_places_daily_checklist_below_avatar_and_keeps_baiyi_dock_entry() {
    let ctx = egui::Context::default();
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let mut skin = UiSkinCache::new();
    let snap = sample_char(vec![DailyQuotaEntry {
        activity_id: "dao_sparring".into(),
        used_today: 2,
        daily_limit: 2,
        banked_charges: 0,
    }]);
    let mut hud_state = WorldHudUiState::default();
    let mut outbound = Vec::new();
    let mut actions = Vec::new();

    // Closed modal: entry capsule beneath top-left avatar + dock 百艺 anchor exist.
    let shapes_closed = run_egui(&ctx, |c| {
        let wctx = WorldHudContext {
            char_snap: &snap,
            game_data: &data,
            active_map_id: "M01",
            active_map: None,
            player_tile: (12.0, 12.0),
            walk_dest_tile: None,
            peer_tiles: &[],
            party_member_count: 0,
            has_party_invite: false,
        };
        show_world_rust_hud_full(
            c,
            &mut hud_state,
            &wctx,
            Some(&catalog),
            &mut skin,
            None,
            &mut outbound,
            &mut actions,
        );
        rotate_guide_anchor_frame(c);
    });
    assert!(shapes_closed > 0);
    let anchors = snapshot_ui_anchors(&ctx);
    let daily_rect = anchors
        .get("hud.btn_daily")
        .expect("daily checklist entry anchor must be registered beneath avatar");
    assert!(daily_rect.top() > 80.0 && daily_rect.left() < 320.0);
    assert!(
        anchors.get("hud.btn_life").is_some(),
        "dock 百艺 entry must remain registered"
    );

    // Opened modal: PendingOnly & All modes + All-Cleared state render cleanly.
    hud_state.daily_checklist_open = true;
    for filter in [DailyChecklistFilter::PendingOnly, DailyChecklistFilter::All] {
        hud_state.daily_checklist_filter = filter;
        let shapes_open = run_egui(&ctx, |c| {
            let entry_rect = render_daily_checklist_entry(
                c,
                &mut hud_state.daily_checklist_open,
                140.0,
                &data,
                &snap,
                Some(&catalog),
                &mut skin,
            );
            assert!(entry_rect.height() > 16.0);
            show_daily_checklist_window(
                c,
                &mut hud_state.daily_checklist_open,
                &mut hud_state.daily_checklist_filter,
                &data,
                &snap,
                "M01",
                Some(&catalog),
                &mut skin,
                &mut outbound,
            );
        });
        assert!(shapes_open > 0);
    }

    // All 7 activities completed -> PendingOnly renders clean all-clear state.
    let all_done_quotas: Vec<DailyQuotaEntry> = data
        .activities
        .activities
        .iter()
        .map(|a| DailyQuotaEntry {
            activity_id: a.id.clone(),
            used_today: a.daily_limit,
            daily_limit: a.daily_limit,
            banked_charges: 0,
        })
        .collect();
    let all_done_snap = sample_char(all_done_quotas);
    let mut filter = DailyChecklistFilter::PendingOnly;
    let mut open = true;
    let shapes_done = run_egui(&ctx, |c| {
        show_daily_checklist_window(
            c,
            &mut open,
            &mut filter,
            &data,
            &all_done_snap,
            "M01",
            Some(&catalog),
            &mut skin,
            &mut outbound,
        );
    });
    assert!(shapes_done > 0);
}
