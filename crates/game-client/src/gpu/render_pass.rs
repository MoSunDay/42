//! Multi-pass scene encoding, surface presentation & offscreen RGBA readback.

#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use crate::catalog::AssetCatalog;
use crate::lighting::collect_scene_point_lights;
use crate::render_core::{Camera25D, ProceduralMeshCache, SceneDrawRequest};

#[cfg(not(target_arch = "wasm32"))]
use super::RenderedFrame;
use super::{FrameDrawStats, WgpuRenderer};

impl WgpuRenderer {
    #[allow(clippy::too_many_arguments)]
    fn encode_scene_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        catalog: &AssetCatalog,
        mesh_cache: &mut ProceduralMeshCache,
        width: u32,
        height: u32,
        camera: &Camera25D,
        time_sec: f32,
        clear_rgba: [f64; 4],
        draws: &[SceneDrawRequest],
    ) -> Result<FrameDrawStats, String> {
        let w = width.max(16);
        let h = height.max(16);
        self.ensure_depth_target(w, h);
        self.postprocess.ensure_targets(&self.device, w, h);
        self.material_atlas
            .sync_from_cpu(&self.queue, &mut self.material_atlas_cpu);

        // Drop stale GPU buffers for any dynamic 3D paper-doll meshes evicted by the LRU cache
        for evicted in mesh_cache.drain_evicted_gpu_keys() {
            self.gpu_meshes.remove(&evicted);
        }

        let batches = self.prepare_frame_batches(catalog, mesh_cache, w, h, camera, draws)?;

        let fog_rgba = if camera.half_height >= 4.2 {
            [clear_rgba[0] as f32, clear_rgba[1] as f32, clear_rgba[2] as f32, 0.34]
        } else {
            [clear_rgba[0] as f32, clear_rgba[1] as f32, clear_rgba[2] as f32, 0.0]
        };
        let cam_uni = camera.to_uniform_with_fog(w, h, time_sec, fog_rgba);
        self.queue
            .write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&cam_uni));

        self.shadow_ssao.upload_uniforms(&self.queue, camera);
        let (pt_lights_uni, pt_count) = collect_scene_point_lights(
            draws,
            &self.extra_point_lights,
            camera.target,
            time_sec,
        );
        self.active_point_light_count = pt_count;
        self.shadow_ssao.upload_point_lights(&self.queue, &pt_lights_uni);
        {
            // Pass 0: Real-time 2.5D orthographic directional shadow depth pass (texel-snapped)
            let mut srp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("guofeng_ortho_shadow_depth_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: self.shadow_ssao.shadow_depth_view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if self.shadow_ssao.config.shadow_enabled {
                srp.set_pipeline(&self.shadow_ssao.shadow_map_pipeline);
                srp.set_bind_group(0, self.shadow_ssao.shadow_pass_bg(), &[]);
                for entry in &batches.standard_draws {
                    if entry.is_phantom || !entry.cast_shadow {
                        continue;
                    }
                    if let Some(gm) = self.gpu_meshes.get(&entry.asset_id) {
                        if let (Some(vb), Some(ib)) = (&gm.opaque_vb, &gm.opaque_ib) {
                            let slot = &self.entity_slots[entry.slot_idx];
                            let bg = if entry.is_skeletal { &slot.bind_group } else { &slot.static_bind_group };
                            srp.set_bind_group(1, bg, &[]);
                            srp.set_vertex_buffer(0, vb.slice(..));
                            srp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                            srp.draw_indexed(0..gm.opaque_index_count, 0, 0..1);
                        }
                    }
                }
            }
        }

        let mut draw_calls = 0usize;
        let mut triangles_submitted = 0usize;
        let mut instanced_vfx_batches = 0usize;

        {
            let scene_view = self.postprocess.scene_view();
            let depth_view = &self.depth_target.as_ref().expect("depth target").view;
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("guofeng_25d_hdr_scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scene_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear_rgba[0],
                            g: clear_rgba[1],
                            b: clear_rgba[2],
                            a: clear_rgba[3],
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            rp.set_bind_group(0, &self.camera_bg, &[]);
            rp.set_bind_group(2, self.material_atlas.bind_group(), &[]);
            rp.set_bind_group(3, self.shadow_ssao.shadow_sample_bg(), &[]);

            // Pass 1: Opaque 6-material Guofeng shading pass (skip translucent stealth phantoms -> Pass 4!)
            rp.set_pipeline(&self.opaque_pipeline);
            for entry in &batches.standard_draws {
                if entry.is_phantom {
                    continue;
                }
                if let Some(gm) = self.gpu_meshes.get(&entry.asset_id) {
                    if let (Some(vb), Some(ib)) = (&gm.opaque_vb, &gm.opaque_ib) {
                        let slot = &self.entity_slots[entry.slot_idx];
                        let bg = if entry.is_skeletal { &slot.bind_group } else { &slot.static_bind_group };
                        rp.set_bind_group(1, bg, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        rp.draw_indexed(0..gm.opaque_index_count, 0, 0..1);
                        draw_calls += 1;
                        triangles_submitted += (gm.opaque_index_count / 3) as usize;
                    }
                }
            }

            // Pass 2: Hue-tinted Guofeng ink outlines (skip terrain/weather/vfx & stealth phantoms)
            rp.set_pipeline(&self.outline_pipeline);
            for entry in &batches.standard_draws {
                if entry.is_phantom {
                    continue;
                }
                let asset_id = entry.asset_id.as_str();
                if asset_id.starts_with("__terrain__:")
                    || asset_id.starts_with("__weather__:")
                    || asset_id.starts_with("__arena__:")
                    || asset_id.starts_with("__vfx_fx__:")
                    || asset_id.starts_with("__dyn_")
                {
                    continue;
                }
                if let Some(gm) = self.gpu_meshes.get(asset_id) {
                    if let (Some(vb), Some(ib)) = (&gm.opaque_vb, &gm.opaque_ib) {
                        let slot = &self.entity_slots[entry.slot_idx];
                        let bg = if entry.is_skeletal { &slot.bind_group } else { &slot.static_bind_group };
                        rp.set_bind_group(1, bg, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        rp.draw_indexed(0..gm.opaque_index_count, 0, 0..1);
                        draw_calls += 1;
                        triangles_submitted += (gm.opaque_index_count / 3) as usize;
                    }
                }
            }

            // Pass 3: Soft elliptical ground contact shadows (blended ON TOP of opaque ground tiles!)
            rp.set_pipeline(&self.shadow_pipeline);
            for entry in &batches.standard_draws {
                if entry.cast_shadow {
                    let slot = &self.entity_slots[entry.slot_idx];
                    rp.set_bind_group(1, &slot.static_bind_group, &[]);
                    rp.draw(0..6, 0..1);
                    draw_calls += 1;
                    triangles_submitted += 2;
                }
            }

        }

        // Pass 3.5: Lightweight orthographic contact SSAO (reads scene depth, multiplies opaque crevices only)
        {
            let scene_view = self.postprocess.scene_view();
            let depth_view = &self.depth_target.as_ref().expect("depth target").view;
            self.shadow_ssao
                .encode_ssao_pass(&self.device, encoder, scene_view, depth_view, w, h);
        }

        // Pass 4 & Pass 5: View-Z sorted translucent + instanced zero-bone additive VFX (LoadOp::Load)
        let has_post_ssao_draws = !batches.translucent_cmds.is_empty()
            || !batches.instanced_additive_batches.is_empty()
            || batches.standard_draws.iter().any(|e| {
                self.gpu_meshes
                    .get(&e.asset_id)
                    .is_some_and(|gm| gm.additive_vb.is_some())
            });
        if has_post_ssao_draws {
            let scene_view = self.postprocess.scene_view();
            let depth_view = &self.depth_target.as_ref().expect("depth target").view;
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("guofeng_25d_translucent_vfx_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scene_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_bind_group(0, &self.camera_bg, &[]);
            rp.set_bind_group(2, self.material_atlas.bind_group(), &[]);
            rp.set_bind_group(3, self.shadow_ssao.shadow_sample_bg(), &[]);
            self.encode_translucent_and_additive_passes(
                &mut rp,
                &batches,
                &mut draw_calls,
                &mut triangles_submitted,
                &mut instanced_vfx_batches,
            );
        }

        // Post-process pass: 4-level Kawase Bloom + shockwave distortion + chromatic/impact frame + ACES + vignette
        self.postprocess.encode_postprocess(
            &self.queue,
            encoder,
            color_view,
            w,
            h,
            camera.vignette_strength,
            time_sec,
            clear_rgba[3] < 0.5,
        );

        Ok(FrameDrawStats {
            draw_calls,
            triangles_submitted,
            gpu_mesh_count: self.gpu_meshes.len(),
            bone_palette_uploads: batches.bone_palette_uploads,
            bone_upload_bytes: batches.bone_upload_bytes,
            instanced_vfx_batches,
            instanced_vfx_instances: batches.instanced_vfx_instances,
        })
    }

    /// Render a live 60 FPS frame directly into a swapchain / WebGPU / WebGL2 `TextureView`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_surface_view(
        &mut self,
        color_view: &wgpu::TextureView,
        catalog: &AssetCatalog,
        mesh_cache: &mut ProceduralMeshCache,
        width: u32,
        height: u32,
        camera: &Camera25D,
        time_sec: f32,
        clear_rgba: [f64; 4],
        draws: &[SceneDrawRequest],
    ) -> Result<FrameDrawStats, String> {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("guofeng_25d_surface_encoder"),
            });
        let stats = self.encode_scene_passes(
            &mut encoder,
            color_view,
            catalog,
            mesh_cache,
            width,
            height,
            camera,
            time_sec,
            clear_rgba,
            draws,
        )?;
        self.queue.submit(std::iter::once(encoder.finish()));
        Ok(stats)
    }

    /// Execute full 4-pass 2.5D Guofeng GPU render into an offscreen RGBA8 texture and read back pixels.
    #[allow(clippy::too_many_arguments)]
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_scene_offscreen(
        &mut self,
        catalog: &AssetCatalog,
        mesh_cache: &mut ProceduralMeshCache,
        width: u32,
        height: u32,
        camera: &Camera25D,
        time_sec: f32,
        clear_rgba: [f64; 4],
        draws: &[SceneDrawRequest],
    ) -> Result<RenderedFrame, String> {
        let t0 = Instant::now();
        let w = width.max(16);
        let h = height.max(16);

        let color_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen_color"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("guofeng_25d_offscreen_encoder"),
            });

        let stats = self.encode_scene_passes(
            &mut encoder,
            &color_view,
            catalog,
            mesh_cache,
            w,
            h,
            camera,
            time_sec,
            clear_rgba,
            draws,
        )?;

        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let staging_size = (padded_bpr as u64) * (h as u64);

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback_staging"),
            size: staging_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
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
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("wgpu device poll failed: {e:?}"))?;
        rx.recv()
            .map_err(|e| format!("Readback channel failed: {e}"))?
            .map_err(|e| format!("Staging buffer map failed: {e:?}"))?;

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

        Ok(RenderedFrame {
            width: w,
            height: h,
            rgba,
            non_bg_pixels,
            draw_calls: stats.draw_calls,
            triangles_submitted: stats.triangles_submitted,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            adapter_name: self.adapter_info.name.clone(),
            gpu_mesh_count: stats.gpu_mesh_count,
            bone_palette_uploads: stats.bone_palette_uploads,
            bone_upload_bytes: stats.bone_upload_bytes,
            instanced_vfx_batches: stats.instanced_vfx_batches,
            instanced_vfx_instances: stats.instanced_vfx_instances,
        })
    }
}

