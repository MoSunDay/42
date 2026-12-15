//! Cross-platform (`Native + wasm32`) `egui 0.36` + `egui-wgpu 0.36` GPU overlay pass.
//!
//! Renders `egui::FullOutput` directly onto any `wgpu::TextureView` (swapchain, WebGPU/WebGL2 canvas,
//! or offscreen texture) using one shared pure-Rust code path for both PC and Web WASM.

#[cfg(not(target_arch = "wasm32"))]
use super::ui_fx_pass::register_ui_fx_resources;
use super::ui_fx_pass::UiFxGpuResources;
#[cfg(not(target_arch = "wasm32"))]
use super::WgpuRenderer;

/// Telemetry counters produced by a single `egui-wgpu` GPU overlay submission.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EguiOverlayStats {
    pub textures_uploaded: usize,
    pub textures_freed: usize,
    pub painted_primitives: usize,
}

/// Upload texture deltas, tessellate `egui::FullOutput`, render onto `target_view`, and free stale textures.
#[allow(clippy::too_many_arguments)]
pub fn render_egui_output_to_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    egui_renderer: &mut egui_wgpu::Renderer,
    ctx: &egui::Context,
    target_view: &wgpu::TextureView,
    phys_w: u32,
    phys_h: u32,
    load_op: wgpu::LoadOp<wgpu::Color>,
    mut full_output: egui::FullOutput,
) -> EguiOverlayStats {
    let mut stats = EguiOverlayStats::default();
    for (id, deltas) in &full_output.textures_delta.set {
        for delta in deltas {
            egui_renderer.update_texture(device, queue, *id, delta);
            stats.textures_uploaded += 1;
        }
    }

    let paint_jobs = ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
    stats.painted_primitives = paint_jobs.len();

    let should_run_pass = !paint_jobs.is_empty() || matches!(load_op, wgpu::LoadOp::Clear(_));
    if should_run_pass {
        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [phys_w.max(1), phys_h.max(1)],
            pixels_per_point: full_output.pixels_per_point.max(0.5),
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("xianmeng_egui_overlay_encoder"),
        });
        if let Some(fx_res) = egui_renderer.callback_resources.get::<UiFxGpuResources>() {
            fx_res.reset_frame_slots();
        }
        let mut cmds = egui_renderer.update_buffers(
            device,
            queue,
            &mut encoder,
            &paint_jobs,
            &screen_desc,
        );
        {
            let rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("xianmeng_egui_overlay_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: load_op,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut rp = rp.forget_lifetime();
            if !paint_jobs.is_empty() {
                egui_renderer.render(&mut rp, &paint_jobs, &screen_desc);
            }
        }
        cmds.push(encoder.finish());
        queue.submit(cmds);
    }

    for id in &full_output.textures_delta.free {
        egui_renderer.free_texture(id);
        stats.textures_freed += 1;
    }
    full_output.textures_delta.clear();
    stats
}

/// Persistent offscreen `egui-wgpu 0.36` renderer retaining font & icon GPU textures across frames.
#[cfg(not(target_arch = "wasm32"))]
pub struct EguiOffscreenRenderer {
    egui_renderer: egui_wgpu::Renderer,
    format: wgpu::TextureFormat,
}

#[cfg(not(target_arch = "wasm32"))]
impl EguiOffscreenRenderer {
    pub fn new(renderer: &WgpuRenderer) -> Self {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut egui_renderer =
            egui_wgpu::Renderer::new(renderer.device(), format, egui_wgpu::RendererOptions::default());
        register_ui_fx_resources(renderer.device(), renderer.queue(), &mut egui_renderer, format);
        Self { egui_renderer, format }
    }

    /// Capture and blur a 1/4-resolution scene backdrop texture for frosted modal `BackdropBlur`.
    pub fn update_backdrop_from_scene(
        &mut self,
        renderer: &WgpuRenderer,
        scene_view: &wgpu::TextureView,
        phys_w: u32,
        phys_h: u32,
    ) {
        if let Some(fx) = self.egui_renderer.callback_resources.get_mut::<UiFxGpuResources>() {
            let mut enc = renderer.device().create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("xianmeng_offscreen_ui_backdrop_blur"),
            });
            fx.update_backdrop_from_scene(renderer.device(), renderer.queue(), &mut enc, scene_view, phys_w, phys_h);
            renderer.queue().submit(std::iter::once(enc.finish()));
        }
    }

    pub fn render_frame(
        &mut self,
        renderer: &WgpuRenderer,
        ctx: &egui::Context,
        width: u32,
        height: u32,
        clear_rgba: [f64; 4],
        full_output: egui::FullOutput,
    ) -> Result<EguiOffscreenFrame, String> {
        let w = width.max(16);
        let h = height.max(16);
        let device = renderer.device();
        let queue = renderer.queue();

        let color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("egui_offscreen_color"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let stats = render_egui_output_to_view(
            device,
            queue,
            &mut self.egui_renderer,
            ctx,
            &color_view,
            w,
            h,
            wgpu::LoadOp::Clear(wgpu::Color {
                r: clear_rgba[0],
                g: clear_rgba[1],
                b: clear_rgba[2],
                a: clear_rgba[3],
            }),
            full_output,
        );

        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("egui_offscreen_readback"),
            size: (padded_bpr as u64) * (h as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut copy_enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("egui_offscreen_copy"),
        });
        copy_enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit(std::iter::once(copy_enc.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("wgpu device poll failed: {e:?}"))?;
        rx.recv()
            .map_err(|e| format!("readback recv failed: {e}"))?
            .map_err(|e| format!("staging map failed: {e:?}"))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|e| format!("get_mapped_range failed: {e:?}"))?;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        let bg_r = (clear_rgba[0] * 255.0).round() as i32;
        let bg_g = (clear_rgba[1] * 255.0).round() as i32;
        let bg_b = (clear_rgba[2] * 255.0).round() as i32;
        let mut non_bg_pixels = 0usize;

        for row in 0..h as usize {
            let start = row * padded_bpr as usize;
            let row_slice = &mapped[start..start + unpadded_bpr as usize];
            rgba.extend_from_slice(row_slice);
            for px in row_slice.as_chunks::<4>().0 {
                let diff = (px[0] as i32 - bg_r).abs()
                    + (px[1] as i32 - bg_g).abs()
                    + (px[2] as i32 - bg_b).abs();
                if diff > 12 {
                    non_bg_pixels += 1;
                }
            }
        }
        drop(mapped);
        staging.unmap();

        Ok(EguiOffscreenFrame { width: w, height: h, rgba, non_bg_pixels, stats })
    }
}

/// GPU readback result for Native offscreen `egui-wgpu` visual verification tests.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct EguiOffscreenFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub non_bg_pixels: usize,
    pub stats: EguiOverlayStats,
}

/// One-shot helper: render a single `egui::FullOutput` into an offscreen RGBA8 GPU target.
#[cfg(not(target_arch = "wasm32"))]
pub fn render_egui_offscreen_rgba(
    renderer: &WgpuRenderer,
    ctx: &egui::Context,
    width: u32,
    height: u32,
    clear_rgba: [f64; 4],
    full_output: egui::FullOutput,
) -> Result<EguiOffscreenFrame, String> {
    let mut off = EguiOffscreenRenderer::new(renderer);
    off.render_frame(renderer, ctx, width, height, clear_rgba, full_output)
}
