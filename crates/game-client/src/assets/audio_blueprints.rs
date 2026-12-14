//! Embedded declarative Guofeng BGM (7) and Combat/UI SFX (62) YAML blueprints.

use super::catalog::EmbeddedBlueprint;

pub const AUDIO_BLUEPRINTS: &[EmbeddedBlueprint] = &[
    // --- 7 Procedural BGM Blueprints ---
    EmbeddedBlueprint { id: "bgm_changan_city", group: "bgm", source: include_str!("../../../../assets/audio/bgm/bgm_changan_city.yaml") },
    EmbeddedBlueprint { id: "bgm_guild_war_battle", group: "bgm", source: include_str!("../../../../assets/audio/bgm/bgm_guild_war_battle.yaml") },
    EmbeddedBlueprint { id: "bgm_jianzhong_leize", group: "bgm", source: include_str!("../../../../assets/audio/bgm/bgm_jianzhong_leize.yaml") },
    EmbeddedBlueprint { id: "bgm_kunlun_huoshan", group: "bgm", source: include_str!("../../../../assets/audio/bgm/bgm_kunlun_huoshan.yaml") },
    EmbeddedBlueprint { id: "bgm_longgong_palace", group: "bgm", source: include_str!("../../../../assets/audio/bgm/bgm_longgong_palace.yaml") },
    EmbeddedBlueprint { id: "bgm_mozhu_manor", group: "bgm", source: include_str!("../../../../assets/audio/bgm/bgm_mozhu_manor.yaml") },
    EmbeddedBlueprint { id: "bgm_taolin_yaowang", group: "bgm", source: include_str!("../../../../assets/audio/bgm/bgm_taolin_yaowang.yaml") },

    // --- 31 Original Procedural SFX Blueprints ---
    EmbeddedBlueprint { id: "sfx_antiheal_cut", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_antiheal_cut.yaml") },
    EmbeddedBlueprint { id: "sfx_artifact_cast", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_artifact_cast.yaml") },
    EmbeddedBlueprint { id: "sfx_artifact_recharge", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_artifact_recharge.yaml") },
    EmbeddedBlueprint { id: "sfx_auction_deal", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_auction_deal.yaml") },
    EmbeddedBlueprint { id: "sfx_buff_shield", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_buff_shield.yaml") },
    EmbeddedBlueprint { id: "sfx_charge_focus", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_charge_focus.yaml") },
    EmbeddedBlueprint { id: "sfx_crit_burst", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_crit_burst.yaml") },
    EmbeddedBlueprint { id: "sfx_fire_lotus", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_fire_lotus.yaml") },
    EmbeddedBlueprint { id: "sfx_heal_aura", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_heal_aura.yaml") },
    EmbeddedBlueprint { id: "sfx_hit_impact", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_hit_impact.yaml") },
    EmbeddedBlueprint { id: "sfx_ice_cage", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_ice_cage.yaml") },
    EmbeddedBlueprint { id: "sfx_lotus_wave", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_lotus_wave.yaml") },
    EmbeddedBlueprint { id: "sfx_mana_drain", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_mana_drain.yaml") },
    EmbeddedBlueprint { id: "sfx_parry_counter", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_parry_counter.yaml") },
    EmbeddedBlueprint { id: "sfx_pet_burn_ignite", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_pet_burn_ignite.yaml") },
    EmbeddedBlueprint { id: "sfx_pet_summon", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_pet_summon.yaml") },
    EmbeddedBlueprint { id: "sfx_phys_ward", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_phys_ward.yaml") },
    EmbeddedBlueprint { id: "sfx_pierce_star", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_pierce_star.yaml") },
    EmbeddedBlueprint { id: "sfx_potential_destroy", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_potential_destroy.yaml") },
    EmbeddedBlueprint { id: "sfx_potential_ignite", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_potential_ignite.yaml") },
    EmbeddedBlueprint { id: "sfx_revive_dew", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_revive_dew.yaml") },
    EmbeddedBlueprint { id: "sfx_seal_talisman", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_seal_talisman.yaml") },
    EmbeddedBlueprint { id: "sfx_shield_break", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_shield_break.yaml") },
    EmbeddedBlueprint { id: "sfx_soul_chime", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_soul_chime.yaml") },
    EmbeddedBlueprint { id: "sfx_sword_rain", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_sword_rain.yaml") },
    EmbeddedBlueprint { id: "sfx_sword_slash", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_sword_slash.yaml") },
    EmbeddedBlueprint { id: "sfx_taixu_jade_renew", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_taixu_jade_renew.yaml") },
    EmbeddedBlueprint { id: "sfx_thunder_strike", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_thunder_strike.yaml") },
    EmbeddedBlueprint { id: "sfx_trade_blocked", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_trade_blocked.yaml") },
    EmbeddedBlueprint { id: "sfx_triple_combo", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_triple_combo.yaml") },
    EmbeddedBlueprint { id: "sfx_ui_jade_click", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_ui_jade_click.yaml") },

    // --- 16 Combat Mechanism SFX Blueprints ---
    EmbeddedBlueprint { id: "sfx_dodge_whoosh", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_dodge_whoosh.yaml") },
    EmbeddedBlueprint { id: "sfx_guard_block", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_guard_block.yaml") },
    EmbeddedBlueprint { id: "sfx_protect_intercept", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_protect_intercept.yaml") },
    EmbeddedBlueprint { id: "sfx_unit_ko", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_unit_ko.yaml") },
    EmbeddedBlueprint { id: "sfx_medicine_use", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_medicine_use.yaml") },
    EmbeddedBlueprint { id: "sfx_medicine_resist", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_medicine_resist.yaml") },
    EmbeddedBlueprint { id: "sfx_seal_resist", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_seal_resist.yaml") },
    EmbeddedBlueprint { id: "sfx_immune_deflect", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_immune_deflect.yaml") },
    EmbeddedBlueprint { id: "sfx_poison_tick", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_poison_tick.yaml") },
    EmbeddedBlueprint { id: "sfx_burn_tick", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_burn_tick.yaml") },
    EmbeddedBlueprint { id: "sfx_daze_stun", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_daze_stun.yaml") },
    EmbeddedBlueprint { id: "sfx_stealth_vanish", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_stealth_vanish.yaml") },
    EmbeddedBlueprint { id: "sfx_pet_recall", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_pet_recall.yaml") },
    EmbeddedBlueprint { id: "sfx_shenyou_revive", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_shenyou_revive.yaml") },
    EmbeddedBlueprint { id: "sfx_cleanse_purify", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_cleanse_purify.yaml") },
    EmbeddedBlueprint { id: "sfx_debuff_shred", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_debuff_shred.yaml") },

    // --- 6 Artifact Archetype SFX Blueprints ---
    EmbeddedBlueprint { id: "sfx_artifact_bell", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_artifact_bell.yaml") },
    EmbeddedBlueprint { id: "sfx_artifact_mirror", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_artifact_mirror.yaml") },
    EmbeddedBlueprint { id: "sfx_artifact_vessel", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_artifact_vessel.yaml") },
    EmbeddedBlueprint { id: "sfx_artifact_drum", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_artifact_drum.yaml") },
    EmbeddedBlueprint { id: "sfx_artifact_weapon", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_artifact_weapon.yaml") },
    EmbeddedBlueprint { id: "sfx_artifact_banner", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_artifact_banner.yaml") },

    // --- 4 Dedicated Pet Element / Special Skill SFX Blueprints ---
    EmbeddedBlueprint { id: "sfx_pet_meteor_rock", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_pet_meteor_rock.yaml") },
    EmbeddedBlueprint { id: "sfx_pet_dragon_rend", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_pet_dragon_rend.yaml") },
    EmbeddedBlueprint { id: "sfx_pet_karma_duality", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_pet_karma_duality.yaml") },
    EmbeddedBlueprint { id: "sfx_pet_nirvana_ember", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_pet_nirvana_ember.yaml") },

    // --- 5 Weapon-Family Windup Swing SFX Blueprints (covering all 10 weapon types) ---
    EmbeddedBlueprint { id: "sfx_swing_sword_blade", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_swing_sword_blade.yaml") },
    EmbeddedBlueprint { id: "sfx_swing_spear_staff", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_swing_spear_staff.yaml") },
    EmbeddedBlueprint { id: "sfx_swing_fan_whip", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_swing_fan_whip.yaml") },
    EmbeddedBlueprint { id: "sfx_swing_hammer_axe", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_swing_hammer_axe.yaml") },
    EmbeddedBlueprint { id: "sfx_swing_string_orb", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_swing_string_orb.yaml") },
    // --- 4 Pet Realm Capture & Hourly Spawn SFX ---
    EmbeddedBlueprint { id: "sfx_capture_throw", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_capture_throw.yaml") },
    EmbeddedBlueprint { id: "sfx_capture_success", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_capture_success.yaml") },
    EmbeddedBlueprint { id: "sfx_capture_fail", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_capture_fail.yaml") },
    EmbeddedBlueprint { id: "sfx_hourly_spawn_gong", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_hourly_spawn_gong.yaml") },
    EmbeddedBlueprint { id: "sfx_life_forge_hammer", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_life_forge_hammer.yaml") },
    EmbeddedBlueprint { id: "sfx_life_alchemy_bell", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_life_alchemy_bell.yaml") },
    EmbeddedBlueprint { id: "sfx_life_artifact_resonate", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_life_artifact_resonate.yaml") },
    EmbeddedBlueprint { id: "sfx_life_jia_celebrate", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_life_jia_celebrate.yaml") },
    // --- 2 XianTier Star-Selection & 7★ 甲+ Burn Gong SFX Blueprints ---
    EmbeddedBlueprint { id: "sfx_star_tier_select", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_star_tier_select.yaml") },
    EmbeddedBlueprint { id: "sfx_star_tier_jia_plus_gong", group: "sfx", source: include_str!("../../../../assets/audio/sfx/sfx_star_tier_jia_plus_gong.yaml") },
];
