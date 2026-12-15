//! Verification gate for TODO #16:
//! 1. Pure-functional `ui_motion` spring convergence, lag-spike resilience, modal unfurl,
//!    button 90ms click bounce, delayed Catch-Up HP bar, and rolling counters.
//! 2. Real `egui-wgpu` GPU shader verification (`ui_fx.wgsl` + `ui_fx_pass.rs`) across BOTH
//!    HDR and WebGL2/LDR headless renderers: 1/4-res Backdrop Blur, 45° Gold Sheen sweep,
//!    Ink-Wash Reveal, and Jade Ripple.

use game_client::gpu::ui_fx_pass::{paint_ui_fx_rect, UiFxParams};
use game_client::gpu::{EguiOffscreenRenderer, WgpuRenderer};
use game_client::ui::egui_host::EguiHostState;
use game_client::ui::ui_motion::{
    paint_catchup_bar, sheen_sweep_intensity, step_button_motion, step_catchup_bar,
    step_modal_motion, step_rolling_number, step_spring_1d, ButtonMotionState, CatchUpBarState,
    ModalMotionState, RollingNumberState, Spring1D, UiMotionStore,
};
use game_client::ui::ui_theme::{BG_INSET, BORDER_GOLD, GOLD_HI, PVP_HI};

#[test]
fn ui_motion_spring_catchup_bar_and_frame_rate_stability() {
    // 1. Spring converges cleanly across 30fps, 60fps, 120fps and survives 250ms lag spikes
    for dt in [1.0f32 / 30.0, 1.0 / 60.0, 1.0 / 120.0, 0.25] {
        let mut s = Spring1D::settled(0.0);
        let steps = (1.2 / dt.min(0.12)).ceil() as usize;
        for _ in 0..steps {
            s = step_spring_1d(s, 1.0, 260.0, 24.0, dt);
            assert!(s.value.is_finite() && s.velocity.is_finite());
            assert!(s.value > -0.2 && s.value < 1.35, "spring diverged at dt={dt}: {:?}", s);
        }
        assert!(
            (s.value - 1.0).abs() < 0.02,
            "spring failed to converge at dt={dt}: {:?}",
            s
        );
    }

    // 2. Modal unfurls smoothly in ~190ms (scale 0.94 -> 1.00, opacity 0 -> 1) and closes cleanly
    let mut modal = ModalMotionState::default();
    for _ in 0..12 {
        modal = step_modal_motion(modal, true, 1.0 / 60.0);
    }
    assert!(modal.opacity > 0.99 && (modal.scale - 1.0).abs() < 1e-3 && modal.ink_reveal > 0.99);
    for _ in 0..10 {
        modal = step_modal_motion(modal, false, 1.0 / 60.0);
    }
    assert!(modal.opacity < 0.01);

    // 3. Button tactile press dip + hover lift + click ripple pulse
    let mut btn = ButtonMotionState::default();
    btn = step_button_motion(btn, true, true, true, 1.0 / 60.0);
    assert!(btn.scale_spring.value < 1.0 && btn.ripple_t == 0.0);
    for _ in 0..15 {
        btn = step_button_motion(btn, true, false, false, 1.0 / 60.0);
    }
    assert!(btn.scale_spring.value > 1.0 && btn.lift_px < -1.0 && btn.ripple_t > 0.5);

    // 4. Delayed Catch-Up HP bar holds briefly after damage hit, then smoothly catches up
    let mut bar = CatchUpBarState::new(1.0);
    bar = step_catchup_bar(bar, 0.45, 1.0 / 60.0);
    assert!((bar.actual_ratio - 0.45).abs() < 1e-4);
    assert!((bar.trail_ratio - 1.0).abs() < 1e-4, "trail must hold immediately after damage");
    for _ in 0..10 {
        bar = step_catchup_bar(bar, 0.45, 1.0 / 60.0);
    }
    assert!(bar.trail_ratio > 0.95, "trail should still hold during 0.28s grace pause");
    for _ in 0..60 {
        bar = step_catchup_bar(bar, 0.45, 1.0 / 60.0);
    }
    assert!(
        (bar.trail_ratio - 0.45).abs() < 0.02,
        "trail must smoothly converge to actual HP, got {}",
        bar.trail_ratio
    );

    // Healing snaps trail cleanly upward
    bar = step_catchup_bar(bar, 0.85, 1.0 / 60.0);
    assert!((bar.actual_ratio - 0.85).abs() < 1e-4 && (bar.trail_ratio - 0.85).abs() < 1e-4);

    // 5. Rolling integer counter & periodic sheen envelope & UiMotionStore
    let mut num = RollingNumberState::new(1000);
    for _ in 0..72 {
        num = step_rolling_number(num, 98_420, 1.0 / 60.0);
    }
    assert_eq!(num.rounded(), 98_420);
    assert!(sheen_sweep_intensity(0.6, 3.5) > 0.5 && sheen_sweep_intensity(2.5, 3.5) == 0.0);

    let mut store = UiMotionStore::new();
    store.advance_clock(1.0 / 60.0);
    assert!(store.step_modal(7, true).opacity > 0.0);
    assert!(store.step_number(9, 500) > 0);
}

#[test]
fn headless_gpu_ui_fx_shader_renders_all_four_modes_on_hdr_and_ldr() {
    for is_ldr in [false, true] {
        let renderer = if is_ldr {
            WgpuRenderer::new_headless_ldr_fallback().expect("headless LDR")
        } else {
            WgpuRenderer::new_headless().expect("headless HDR")
        };
        let mut off = EguiOffscreenRenderer::new(&renderer);
        let device = renderer.device();
        let queue = renderer.queue();

        // Upload a colorful synthetic 256×128 3D scene texture and run 1/4-res Kawase backdrop blur!
        let sw = 256u32;
        let sh = 128u32;
        let scene_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test_scene_for_ui_blur"),
            size: wgpu::Extent3d { width: sw, height: sh, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut scene_rgba = vec![0u8; (sw * sh * 4) as usize];
        for y in 0..sh {
            for x in 0..sw {
                let i = ((y * sw + x) * 4) as usize;
                scene_rgba[i] = ((x * 255) / sw) as u8;
                scene_rgba[i + 1] = ((y * 255) / sh) as u8;
                scene_rgba[i + 2] = if ((x / 16) + (y / 16)) % 2 == 0 { 220 } else { 70 };
                scene_rgba[i + 3] = 255;
            }
        }
        queue.write_texture(
            scene_tex.as_image_copy(),
            &scene_rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(sw * 4), rows_per_image: Some(sh) },
            wgpu::Extent3d { width: sw, height: sh, depth_or_array_layers: 1 },
        );
        let scene_view = scene_tex.create_view(&wgpu::TextureViewDescriptor::default());
        off.update_backdrop_from_scene(&renderer, &scene_view, sw, sh);

        let host = EguiHostState::new();
        let render_at_time = |off: &mut EguiOffscreenRenderer, t: f32| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(512.0, 256.0))),
                ..Default::default()
            };
            let out = host.ctx.run_ui(raw, |ui| {
                let p = ui.ctx().layer_painter(egui::LayerId::background());
                // 4 distinct quadrants testing all 4 GPU dynamic UI FX modes + CatchUp HP Bar
                paint_ui_fx_rect(&p, egui::Rect::from_min_size(egui::pos2(12.0, 12.0), egui::vec2(230.0, 108.0)), UiFxParams::frosted_backdrop(t, 12.0, 1.0));
                paint_ui_fx_rect(&p, egui::Rect::from_min_size(egui::pos2(268.0, 12.0), egui::vec2(230.0, 108.0)), UiFxParams::gold_sheen(t, 10.0, 1.0));
                paint_ui_fx_rect(&p, egui::Rect::from_min_size(egui::pos2(12.0, 134.0), egui::vec2(230.0, 108.0)), UiFxParams::ink_reveal(t, 10.0, 0.72));
                paint_ui_fx_rect(&p, egui::Rect::from_min_size(egui::pos2(268.0, 134.0), egui::vec2(230.0, 90.0)), UiFxParams::jade_ripple(t, 10.0, 0.42));
                paint_catchup_bar(
                    &p,
                    egui::Rect::from_min_size(egui::pos2(268.0, 232.0), egui::vec2(230.0, 12.0)),
                    CatchUpBarState { actual_ratio: 0.45, trail_ratio: 0.82, hold_timer: 0.2 },
                    PVP_HI,
                    GOLD_HI,
                    BG_INSET,
                    BORDER_GOLD,
                    4.0,
                );
            });
            off.render_frame(&renderer, &host.ctx, 512, 256, [0.02, 0.03, 0.05, 1.0], out)
                .expect("offscreen egui UI FX frame")
        };

        let f_a = render_at_time(&mut off, 0.48);
        let f_b = render_at_time(&mut off, 0.82);

        // Verify every quadrant rendered visible GPU shader pixels
        let quad_lit = |frame: &[u8], rx: std::ops::Range<usize>, ry: std::ops::Range<usize>| -> usize {
            let mut n = 0usize;
            for y in ry {
                for x in rx.clone() {
                    let i = (y * 512 + x) * 4;
                    if frame[i] as i32 + frame[i + 1] as i32 + frame[i + 2] as i32 > 45 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(quad_lit(&f_a.rgba, 20..235, 20..115) > 8_000, "BackdropBlur quadrant blank (is_ldr={is_ldr})");
        assert!(quad_lit(&f_a.rgba, 275..490, 20..115) > 1_000, "GoldSheen quadrant blank (is_ldr={is_ldr})");
        assert!(quad_lit(&f_a.rgba, 20..235, 140..235) > 2_000, "InkReveal quadrant blank (is_ldr={is_ldr})");
        assert!(quad_lit(&f_a.rgba, 275..490, 140..220) > 1_000, "JadeRipple quadrant blank (is_ldr={is_ldr})");

        // Verify GoldSheen sweep genuinely animates across time t=0.25s -> t=0.78s!
        let mut sheen_moved = 0usize;
        for y in 20..115 {
            for x in 275..490 {
                let i = (y * 512 + x) * 4;
                let d = (f_a.rgba[i] as i32 - f_b.rgba[i] as i32).abs()
                    + (f_a.rgba[i + 1] as i32 - f_b.rgba[i + 1] as i32).abs()
                    + (f_a.rgba[i + 2] as i32 - f_b.rgba[i + 2] as i32).abs();
                if d > 20 {
                    sheen_moved += 1;
                }
            }
        }
        assert!(
            sheen_moved > 800,
            "45-degree GoldSheen sweep must animate across time (is_ldr={is_ldr}, moved={sheen_moved})"
        );
    }
}
