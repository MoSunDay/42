//! Compile-time embedded pure-text declarative UI blueprints (`assets/ui/*.yaml`),
//! zero static PNGs, shared identically by Native Desktop and Web WASM `game-client`.

use super::catalog::EmbeddedBlueprint;

pub const UI_BLUEPRINTS: &[EmbeddedBlueprint] = &[
    EmbeddedBlueprint { id: "ui_login_plaque_banner", group: "ui", source: include_str!("../../../../assets/ui/ui_login_plaque_banner.yaml") },
    EmbeddedBlueprint { id: "ui_login_card_frame", group: "ui", source: include_str!("../../../../assets/ui/ui_login_card_frame.yaml") },
    EmbeddedBlueprint { id: "ui_creator_rail_frame", group: "ui", source: include_str!("../../../../assets/ui/ui_creator_rail_frame.yaml") },
    EmbeddedBlueprint { id: "ui_creator_bar_frame", group: "ui", source: include_str!("../../../../assets/ui/ui_creator_bar_frame.yaml") },
    EmbeddedBlueprint { id: "ui_input_slot_9slice", group: "ui", source: include_str!("../../../../assets/ui/ui_input_slot_9slice.yaml") },
    EmbeddedBlueprint { id: "ui_input_slot_focus_9slice", group: "ui", source: include_str!("../../../../assets/ui/ui_input_slot_focus_9slice.yaml") },
    EmbeddedBlueprint { id: "ui_btn_cta_gold_9slice", group: "ui", source: include_str!("../../../../assets/ui/ui_btn_cta_gold_9slice.yaml") },
    EmbeddedBlueprint { id: "ui_btn_cta_gold_hover_9slice", group: "ui", source: include_str!("../../../../assets/ui/ui_btn_cta_gold_hover_9slice.yaml") },
    EmbeddedBlueprint { id: "ui_btn_jade_9slice", group: "ui", source: include_str!("../../../../assets/ui/ui_btn_jade_9slice.yaml") },
    EmbeddedBlueprint { id: "ui_btn_chip_active_9slice", group: "ui", source: include_str!("../../../../assets/ui/ui_btn_chip_active_9slice.yaml") },
    EmbeddedBlueprint { id: "ui_divider_cloud", group: "ui", source: include_str!("../../../../assets/ui/ui_divider_cloud.yaml") },
    EmbeddedBlueprint { id: "ui_emblem_sword_crest", group: "ui", source: include_str!("../../../../assets/ui/ui_emblem_sword_crest.yaml") },
    EmbeddedBlueprint { id: "ui_emblem_dice", group: "ui", source: include_str!("../../../../assets/ui/ui_emblem_dice.yaml") },
    EmbeddedBlueprint { id: "ui_emblem_reset", group: "ui", source: include_str!("../../../../assets/ui/ui_emblem_reset.yaml") },
    EmbeddedBlueprint { id: "ui_emblem_rotate", group: "ui", source: include_str!("../../../../assets/ui/ui_emblem_rotate.yaml") },
    EmbeddedBlueprint { id: "ui_emblem_gender_male", group: "ui", source: include_str!("../../../../assets/ui/ui_emblem_gender_male.yaml") },
    EmbeddedBlueprint { id: "ui_emblem_gender_female", group: "ui", source: include_str!("../../../../assets/ui/ui_emblem_gender_female.yaml") },
    EmbeddedBlueprint { id: "ui_emblem_back", group: "ui", source: include_str!("../../../../assets/ui/ui_emblem_back.yaml") },
    EmbeddedBlueprint { id: "ui_emblem_lotus", group: "ui", source: include_str!("../../../../assets/ui/ui_emblem_lotus.yaml") },
    EmbeddedBlueprint { id: "ui_life_emblem_forge", group: "ui", source: include_str!("../../../../assets/ui/ui_life_emblem_forge.yaml") },
    EmbeddedBlueprint { id: "ui_life_emblem_alchemy", group: "ui", source: include_str!("../../../../assets/ui/ui_life_emblem_alchemy.yaml") },
    EmbeddedBlueprint { id: "ui_life_emblem_artifact", group: "ui", source: include_str!("../../../../assets/ui/ui_life_emblem_artifact.yaml") },
    EmbeddedBlueprint { id: "ui_life_emblem_taming", group: "ui", source: include_str!("../../../../assets/ui/ui_life_emblem_taming.yaml") },
    EmbeddedBlueprint { id: "ui_life_seal_gold_sovereign", group: "ui", source: include_str!("../../../../assets/ui/ui_life_seal_gold_sovereign.yaml") },
    EmbeddedBlueprint { id: "ui_life_seal_purple_sage", group: "ui", source: include_str!("../../../../assets/ui/ui_life_seal_purple_sage.yaml") },
    EmbeddedBlueprint { id: "ui_life_seal_cinnabar_virtuoso", group: "ui", source: include_str!("../../../../assets/ui/ui_life_seal_cinnabar_virtuoso.yaml") },
    EmbeddedBlueprint { id: "ui_life_seal_cyan_jade", group: "ui", source: include_str!("../../../../assets/ui/ui_life_seal_cyan_jade.yaml") },
    EmbeddedBlueprint { id: "ui_life_seal_ink_jade", group: "ui", source: include_str!("../../../../assets/ui/ui_life_seal_ink_jade.yaml") },
    EmbeddedBlueprint { id: "ui_star_tier_wu_minus", group: "ui", source: include_str!("../../../../assets/ui/ui_star_tier_wu_minus.yaml") },
    EmbeddedBlueprint { id: "ui_star_tier_wu", group: "ui", source: include_str!("../../../../assets/ui/ui_star_tier_wu.yaml") },
    EmbeddedBlueprint { id: "ui_star_tier_ding", group: "ui", source: include_str!("../../../../assets/ui/ui_star_tier_ding.yaml") },
    EmbeddedBlueprint { id: "ui_star_tier_bing", group: "ui", source: include_str!("../../../../assets/ui/ui_star_tier_bing.yaml") },
    EmbeddedBlueprint { id: "ui_star_tier_yi", group: "ui", source: include_str!("../../../../assets/ui/ui_star_tier_yi.yaml") },
    EmbeddedBlueprint { id: "ui_star_tier_jia", group: "ui", source: include_str!("../../../../assets/ui/ui_star_tier_jia.yaml") },
    EmbeddedBlueprint { id: "ui_star_tier_jia_plus", group: "ui", source: include_str!("../../../../assets/ui/ui_star_tier_jia_plus.yaml") },
];

/// Look up an embedded pure-text declarative UI YAML blueprint by ID.
pub fn find_embedded_ui_yaml(id: &str) -> Option<&'static str> {
    UI_BLUEPRINTS.iter().find(|bp| bp.id == id).map(|bp| bp.source)
}
