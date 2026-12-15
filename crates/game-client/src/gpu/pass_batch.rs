//! Per-frame draw classification, zero-bone static VFX instancing batch builder,
//! and back-to-front translucent view-space Z sorting.

use std::collections::BTreeMap;

use xianforge_core::core::math3d::Vec3;

use crate::catalog::AssetCatalog;
use crate::anim_blend::evaluate_gpu_skinning_palette_with_spring;
use crate::render_core::{
    BonePaletteUniform, Camera25D, ProceduralMeshCache, SceneDrawRequest,
};

use super::instanced_vfx::{
    is_instanced_static_vfx, sort_translucent_back_to_front, VfxInstanceRaw,
};
use super::WgpuRenderer;

pub(super) struct StandardDrawEntry {
    pub(super) slot_idx: usize,
    pub(super) asset_id: String,
    pub(super) cast_shadow: bool,
    pub(super) is_skeletal: bool,
    pub(super) is_phantom: bool,
}

pub(super) enum TranslucentCmd {
    Standard {
        slot_idx: usize,
        asset_id: String,
        is_skeletal: bool,
        use_opaque_mesh: bool,
    },
    Instanced {
        asset_id: String,
        instance_range: std::ops::Range<u32>,
    },
}

pub(super) struct InstancedBatch {
    pub(super) asset_id: String,
    pub(super) instance_range: std::ops::Range<u32>,
}

pub(super) struct PreparedFrameBatches {
    pub(super) standard_draws: Vec<StandardDrawEntry>,
    pub(super) translucent_cmds: Vec<TranslucentCmd>,
    pub(super) instanced_additive_batches: Vec<InstancedBatch>,
    pub(super) bone_palette_uploads: usize,
    pub(super) bone_upload_bytes: usize,
    pub(super) instanced_vfx_instances: usize,
}

impl WgpuRenderer {
    pub(super) fn prepare_frame_batches(
        &mut self,
        catalog: &AssetCatalog,
        mesh_cache: &mut ProceduralMeshCache,
        width: u32,
        height: u32,
        camera: &Camera25D,
        draws: &[SceneDrawRequest],
    ) -> Result<PreparedFrameBatches, String> {
        let (view_mat, _) = camera.view_and_proj(width, height);
        let bone_bytes = std::mem::size_of::<BonePaletteUniform>();

        let mut standard_draws = Vec::with_capacity(draws.len());
        let mut raw_translucent: Vec<(f32, RawTranslucent)> = Vec::new();
        let mut ground_translucent_by_asset: BTreeMap<String, Vec<VfxInstanceRaw>> = BTreeMap::new();
        let mut barrier_translucent_by_asset: BTreeMap<String, Vec<(f32, VfxInstanceRaw)>> = BTreeMap::new();
        let mut additive_by_asset: BTreeMap<String, Vec<VfxInstanceRaw>> = BTreeMap::new();
        let mut standard_slot_cursor = 0usize;
        let mut bone_palette_uploads = 0usize;

        for req in draws {
            let world_v = Vec3::new(req.world_pos[0], req.world_pos[1], req.world_pos[2]);
            let view_z = view_mat.transform_point(world_v).z;

            if let Some(ref dyn_mesh) = req.dynamic_mesh {
                self.upsert_dynamic_gpu_mesh(dyn_mesh);
                let entity_uni = req.to_entity_uniform(dyn_mesh);
                let slot_idx = standard_slot_cursor;
                standard_slot_cursor += 1;
                self.ensure_entity_slots(standard_slot_cursor);
                self.queue.write_buffer(
                    &self.entity_slots[slot_idx].entity_buf,
                    0,
                    bytemuck::bytes_of(&entity_uni),
                );
                let has_translucent = self
                    .gpu_meshes
                    .get(&req.asset_id)
                    .is_some_and(|gm| gm.translucent_index_count > 0);
                if has_translucent {
                    raw_translucent.push((
                        view_z,
                        RawTranslucent::Standard {
                            slot_idx,
                            asset_id: req.asset_id.clone(),
                            is_skeletal: false,
                            use_opaque_mesh: false,
                        },
                    ));
                }
                standard_draws.push(StandardDrawEntry {
                    slot_idx,
                    asset_id: req.asset_id.clone(),
                    cast_shadow: req.cast_shadow,
                    is_skeletal: false,
                    is_phantom: false,
                });
                continue;
            }

            let (model, compiled) = mesh_cache.get_or_compile(catalog, &req.asset_id)?;
            let entity_uni = req.to_entity_uniform(compiled);
            let bone_count = compiled.bone_names.len();
            let instanced = is_instanced_static_vfx(&req.asset_id, bone_count, false);

            if !self.gpu_meshes.contains_key(&compiled.asset_id) {
                let c = compiled.clone();
                self.ensure_gpu_mesh(&c);
            }

            if instanced {
                let inst = VfxInstanceRaw::from_entity_uniform(&entity_uni);
                if let Some(gm) = self.gpu_meshes.get(&req.asset_id) {
                    if gm.translucent_index_count > 0 {
                        if req.asset_id.starts_with("__vfx_fx__:circle:") && req.world_pos[1] <= 0.35 {
                            // Coplanar ground decals always sit underneath standing actors -> 1 instanced draw per motif!
                            ground_translucent_by_asset
                                .entry(req.asset_id.clone())
                                .or_default()
                                .push(inst);
                        } else if req.asset_id.starts_with("__vfx_fx__:barrier:") {
                            // Thin-rim center-transparent Fresnel barriers batch cleanly per variant (back-to-front sorted).
                            barrier_translucent_by_asset
                                .entry(req.asset_id.clone())
                                .or_default()
                                .push((view_z, inst));
                        } else {
                            raw_translucent.push((
                                view_z,
                                RawTranslucent::Instanced {
                                    asset_id: req.asset_id.clone(),
                                    inst,
                                },
                            ));
                        }
                    }
                    if gm.additive_index_count > 0 {
                        additive_by_asset
                            .entry(req.asset_id.clone())
                            .or_default()
                            .push(inst);
                    }
                }
                continue;
            }

            let is_skeletal = bone_count > 1;
            let slot_idx = standard_slot_cursor;
            standard_slot_cursor += 1;
            let palette_uni = if is_skeletal {
                Some(evaluate_gpu_skinning_palette_with_spring(
                    model,
                    &compiled.bone_names,
                    req.anim_name.as_deref(),
                    req.time_sec,
                    req.anim_blend.as_ref(),
                    Some(req.world_pos),
                ))
            } else {
                None
            };
            self.ensure_entity_slots(standard_slot_cursor);
            let slot = &self.entity_slots[slot_idx];
            self.queue
                .write_buffer(&slot.entity_buf, 0, bytemuck::bytes_of(&entity_uni));
            if let Some(pu) = palette_uni {
                self.queue
                    .write_buffer(&slot.palette_buf, 0, bytemuck::bytes_of(&pu));
                bone_palette_uploads += 1;
            }
            let is_phantom = req.dye_tint[3] < -0.01;
            if let Some(gm) = self.gpu_meshes.get(&req.asset_id) {
                if is_phantom && gm.opaque_index_count > 0 {
                    raw_translucent.push((
                        view_z,
                        RawTranslucent::Standard {
                            slot_idx,
                            asset_id: req.asset_id.clone(),
                            is_skeletal,
                            use_opaque_mesh: true,
                        },
                    ));
                }
                if gm.translucent_index_count > 0 {
                    raw_translucent.push((
                        view_z,
                        RawTranslucent::Standard {
                            slot_idx,
                            asset_id: req.asset_id.clone(),
                            is_skeletal,
                            use_opaque_mesh: false,
                        },
                    ));
                }
            }
            standard_draws.push(StandardDrawEntry {
                slot_idx,
                asset_id: req.asset_id.clone(),
                cast_shadow: req.cast_shadow,
                is_skeletal,
                is_phantom,
            });
        }

        // Strict back-to-front view-space Z sort for ALL translucent meshes (standard + instanced)!
        sort_translucent_back_to_front(&mut raw_translucent);

        // Pack all translucent & additive instanced VFX into ONE contiguous GPU InstanceBuffer
        let mut all_instances: Vec<VfxInstanceRaw> = Vec::new();
        let mut translucent_cmds: Vec<TranslucentCmd> =
            Vec::with_capacity(raw_translucent.len() + ground_translucent_by_asset.len() + barrier_translucent_by_asset.len());

        // Pass 4a: Coplanar ground decals first (underneath all standing actors & barriers)
        for (asset_id, list) in ground_translucent_by_asset {
            let start = all_instances.len() as u32;
            all_instances.extend_from_slice(&list);
            let end = all_instances.len() as u32;
            translucent_cmds.push(TranslucentCmd::Instanced {
                asset_id,
                instance_range: start..end,
            });
        }

        // Pass 4b: Back-to-front Z-sorted standard translucent meshes (hair, ribbons, stealth phantoms)
        for (_, item) in raw_translucent {
            match item {
                RawTranslucent::Standard {
                    slot_idx,
                    asset_id,
                    is_skeletal,
                    use_opaque_mesh,
                } => translucent_cmds.push(TranslucentCmd::Standard {
                    slot_idx,
                    asset_id,
                    is_skeletal,
                    use_opaque_mesh,
                }),
                RawTranslucent::Instanced { asset_id, inst } => {
                    let idx = all_instances.len() as u32;
                    all_instances.push(inst);
                    // Merge adjacent same-mesh translucent instances without violating Z order!
                    if let Some(TranslucentCmd::Instanced {
                        asset_id: prev_id,
                        instance_range,
                    }) = translucent_cmds.last_mut()
                    {
                        if *prev_id == asset_id && instance_range.end == idx {
                            instance_range.end = idx + 1;
                            continue;
                        }
                    }
                    translucent_cmds.push(TranslucentCmd::Instanced {
                        asset_id,
                        instance_range: idx..(idx + 1),
                    });
                }
            }
        }

        // Pass 4c: Back-to-front sorted Fresnel barrier batches (1 instanced draw call per barrier variant)
        for (asset_id, mut list) in barrier_translucent_by_asset {
            sort_translucent_back_to_front(&mut list);
            let start = all_instances.len() as u32;
            for (_, inst) in list {
                all_instances.push(inst);
            }
            let end = all_instances.len() as u32;
            translucent_cmds.push(TranslucentCmd::Instanced {
                asset_id,
                instance_range: start..end,
            });
        }

        // Commutative additive zero-bone VFX: merge every instance of each unique mesh into 1 draw call!
        let mut instanced_additive_batches = Vec::with_capacity(additive_by_asset.len());
        for (asset_id, list) in additive_by_asset {
            let start = all_instances.len() as u32;
            all_instances.extend_from_slice(&list);
            let end = all_instances.len() as u32;
            instanced_additive_batches.push(InstancedBatch {
                asset_id,
                instance_range: start..end,
            });
        }

        let instanced_vfx_instances = all_instances.len();
        self.instanced_vfx
            .upload_instances(&self.device, &self.queue, &all_instances);

        Ok(PreparedFrameBatches {
            standard_draws,
            translucent_cmds,
            instanced_additive_batches,
            bone_palette_uploads,
            bone_upload_bytes: bone_palette_uploads * bone_bytes,
            instanced_vfx_instances,
        })
    }

    pub(super) fn encode_translucent_and_additive_passes<'a>(
        &'a self,
        rp: &mut wgpu::RenderPass<'a>,
        batches: &PreparedFrameBatches,
        draw_calls: &mut usize,
        triangles_submitted: &mut usize,
        instanced_vfx_batches: &mut usize,
    ) {
        // Pass 4: View-Z back-to-front sorted translucent pass (standard + instanced zero-bone VFX!)
        let mut active_trans_instanced: Option<bool> = None;
        for cmd in &batches.translucent_cmds {
            match cmd {
                TranslucentCmd::Standard { slot_idx, asset_id, is_skeletal, use_opaque_mesh } => {
                    if let Some(gm) = self.gpu_meshes.get(asset_id) {
                        let mesh_pair = if *use_opaque_mesh {
                            gm.opaque_vb.as_ref().zip(gm.opaque_ib.as_ref()).map(|(v, i)| (v, i, gm.opaque_index_count))
                        } else {
                            gm.translucent_vb.as_ref().zip(gm.translucent_ib.as_ref()).map(|(v, i)| (v, i, gm.translucent_index_count))
                        };
                        if let Some((vb, ib, idx_count)) = mesh_pair {
                            if active_trans_instanced != Some(false) {
                                rp.set_pipeline(&self.translucent_pipeline);
                                active_trans_instanced = Some(false);
                            }
                            let slot = &self.entity_slots[*slot_idx];
                            let bg = if *is_skeletal { &slot.bind_group } else { &slot.static_bind_group };
                            rp.set_bind_group(1, bg, &[]);
                            rp.set_vertex_buffer(0, vb.slice(..));
                            rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                            rp.draw_indexed(0..idx_count, 0, 0..1);
                            *draw_calls += 1;
                            *triangles_submitted += (idx_count / 3) as usize;
                        }
                    }
                }
                TranslucentCmd::Instanced { asset_id, instance_range } => {
                    if let Some(gm) = self.gpu_meshes.get(asset_id) {
                        if let (Some(vb), Some(ib)) = (&gm.translucent_vb, &gm.translucent_ib) {
                            if active_trans_instanced != Some(true) {
                                rp.set_pipeline(&self.instanced_vfx.translucent_pipeline);
                                rp.set_vertex_buffer(1, self.instanced_vfx.instance_buf.slice(..));
                                active_trans_instanced = Some(true);
                            }
                            let inst_n = (instance_range.end - instance_range.start) as usize;
                            rp.set_vertex_buffer(0, vb.slice(..));
                            rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                            rp.draw_indexed(0..gm.translucent_index_count, 0, instance_range.clone());
                            *draw_calls += 1;
                            *instanced_vfx_batches += 1;
                            *triangles_submitted += (gm.translucent_index_count / 3) as usize * inst_n;
                        }
                    }
                }
            }
        }

        // Pass 5A: Standard additive pass (skeletal VFX blueprints, dynamic weapon trails & particle pool)
        rp.set_pipeline(&self.additive_vfx_pipeline);
        for entry in &batches.standard_draws {
            if let Some(gm) = self.gpu_meshes.get(&entry.asset_id) {
                if let (Some(vb), Some(ib)) = (&gm.additive_vb, &gm.additive_ib) {
                    let slot = &self.entity_slots[entry.slot_idx];
                    let bg = if entry.is_skeletal { &slot.bind_group } else { &slot.static_bind_group };
                    rp.set_bind_group(1, bg, &[]);
                    rp.set_vertex_buffer(0, vb.slice(..));
                    rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    rp.draw_indexed(0..gm.additive_index_count, 0, 0..1);
                    *draw_calls += 1;
                    *triangles_submitted += (gm.additive_index_count / 3) as usize;
                }
            }
        }

        // Pass 5B: Instanced zero-bone additive VFX fast path (1 draw call per unique mesh family!)
        if !batches.instanced_additive_batches.is_empty() {
            rp.set_pipeline(&self.instanced_vfx.additive_pipeline);
            rp.set_vertex_buffer(1, self.instanced_vfx.instance_buf.slice(..));
            for batch in &batches.instanced_additive_batches {
                if let Some(gm) = self.gpu_meshes.get(&batch.asset_id) {
                    if let (Some(vb), Some(ib)) = (&gm.additive_vb, &gm.additive_ib) {
                        let inst_n = (batch.instance_range.end - batch.instance_range.start) as usize;
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        rp.draw_indexed(0..gm.additive_index_count, 0, batch.instance_range.clone());
                        *draw_calls += 1;
                        *instanced_vfx_batches += 1;
                        *triangles_submitted += (gm.additive_index_count / 3) as usize * inst_n;
                    }
                }
            }
        }
    }
}

enum RawTranslucent {
    Standard {
        slot_idx: usize,
        asset_id: String,
        is_skeletal: bool,
        use_opaque_mesh: bool,
    },
    Instanced {
        asset_id: String,
        inst: VfxInstanceRaw,
    },
}
