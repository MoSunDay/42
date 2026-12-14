//! Cached offscreen HDR main render target and 4-level Kawase Bloom mip pyramid.

use super::{PostProcessState, BLOOM_MIP_COUNT};

pub(super) struct BloomMipTarget {
    pub(super) _texture: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) sample_bg: wgpu::BindGroup,
}

pub(super) struct PostProcessTargets {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) _scene_texture: wgpu::Texture,
    pub(super) scene_view: wgpu::TextureView,
    pub(super) scene_sample_bg: wgpu::BindGroup,
    pub(super) bloom_mips: [BloomMipTarget; BLOOM_MIP_COUNT],
    pub(super) composite_bg: wgpu::BindGroup,
}

impl PostProcessState {
    pub(crate) fn ensure_targets(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let recreate = self
            .targets
            .as_ref()
            .is_none_or(|t| t.width != width || t.height != height);
        if !recreate {
            return;
        }

        let make_tex = |label: &str, w: u32, h: u32| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w.max(1),
                    height: h.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.scene_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            (tex, view)
        };

        let make_single_bg = |label: &str, view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.single_tex_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                    },
                ],
            })
        };

        let (scene_texture, scene_view) = make_tex("hdr_scene_color", width, height);
        let scene_sample_bg = make_single_bg("hdr_scene_sample_bg", &scene_view);

        let mut mw = width;
        let mut mh = height;
        let bloom_mips = std::array::from_fn(|idx| {
            mw = (mw / 2).max(1);
            mh = (mh / 2).max(1);
            let (texture, view) = make_tex(&format!("kawase_bloom_mip_{idx}"), mw, mh);
            let sample_bg = make_single_bg(&format!("kawase_bloom_bg_{idx}"), &view);
            BloomMipTarget {
                _texture: texture,
                view,
                sample_bg,
            }
        });

        let composite_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hdr_composite_bg"),
            layout: &self.composite_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&bloom_mips[0].view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.lut_view),
                },
            ],
        });

        self.targets = Some(PostProcessTargets {
            width,
            height,
            _scene_texture: scene_texture,
            scene_view,
            scene_sample_bg,
            bloom_mips,
            composite_bg,
        });
    }

    pub(crate) fn scene_view(&self) -> &wgpu::TextureView {
        &self
            .targets
            .as_ref()
            .expect("postprocess targets must be ensured before scene_view()")
            .scene_view
    }
}
