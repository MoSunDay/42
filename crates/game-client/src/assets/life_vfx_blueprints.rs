//! Embedded declarative XianLife crafting/taming celebration VFX blueprints.

use super::catalog::EmbeddedBlueprint;

pub const LIFE_VFX_BLUEPRINTS: &[EmbeddedBlueprint] = &[
    EmbeddedBlueprint { id: "vfx_life_forge_jia", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_life_forge_jia.yaml") },
    EmbeddedBlueprint { id: "vfx_life_alchemy_double", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_life_alchemy_double.yaml") },
    EmbeddedBlueprint { id: "vfx_life_artifact_cast", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_life_artifact_cast.yaml") },
    EmbeddedBlueprint { id: "vfx_life_taming_guard", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_life_taming_guard.yaml") },
];
