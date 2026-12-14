//! Modular 2.5D Guofeng WGSL shaders compiled into a single WGSL source string shared by
//! Native `wgpu` (Vulkan/Metal/DX12) and WASM (WebGPU/WebGL2) backends.

/// Canonical concatenated WGSL shader source for all 2.5D Guofeng rendering passes.
pub const GUOFENG_25D_WGSL: &str = concat!(
    include_str!("guofeng_25d/01_uniforms_vertex.wgsl"),
    "\n",
    include_str!("guofeng_25d/02_vfx_frag.wgsl"),
    "\n",
    include_str!("guofeng_25d/03_env_frag.wgsl"),
    "\n",
    include_str!("guofeng_25d/04_character_passes.wgsl"),
    "\n",
    include_str!("guofeng_25d/05_instanced_vfx.wgsl"),
);

/// Standalone WGSL source for 2.5D orthographic directional shadow map + lightweight depth SSAO.
pub const SHADOW_SSAO_WGSL: &str = include_str!("guofeng_25d/06_shadow_ssao.wgsl");
