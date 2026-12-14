//! Single Source of Truth for ALL VFX -> SFX, Artifact Archetype -> SFX,
//! Weapon Family -> Swing SFX, Combat Mechanism -> SFX & 3-Beat Audio Plans.
//!
//! Shared directly by `xianforge-core`, `xianforge-studio`, and `game-client` so Studio
//! previews and live combat playback NEVER drift!

/// 3-beat combat soundscape plan aligned to `Windup -> Impact (HitFrame) -> Afterglow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreeBeatAudioPlan {
    pub windup_sfx: &'static str,
    pub impact_sfx: &'static str,
    pub tail_sfx: Option<&'static str>,
}

/// Complete registry of all 62 canonical production SFX blueprints (`31 original + 31 P4 expansion`).
pub const ALL_CANONICAL_SFX_IDS: &[&str] = &[
    // --- 31 Original SFX ---
    "sfx_antiheal_cut",
    "sfx_artifact_cast",
    "sfx_artifact_recharge",
    "sfx_auction_deal",
    "sfx_buff_shield",
    "sfx_charge_focus",
    "sfx_crit_burst",
    "sfx_fire_lotus",
    "sfx_heal_aura",
    "sfx_hit_impact",
    "sfx_ice_cage",
    "sfx_lotus_wave",
    "sfx_mana_drain",
    "sfx_parry_counter",
    "sfx_pet_burn_ignite",
    "sfx_pet_summon",
    "sfx_phys_ward",
    "sfx_pierce_star",
    "sfx_potential_destroy",
    "sfx_potential_ignite",
    "sfx_revive_dew",
    "sfx_seal_talisman",
    "sfx_shield_break",
    "sfx_soul_chime",
    "sfx_sword_rain",
    "sfx_sword_slash",
    "sfx_taixu_jade_renew",
    "sfx_thunder_strike",
    "sfx_trade_blocked",
    "sfx_triple_combo",
    "sfx_ui_jade_click",
    // --- 16 Combat Mechanism SFX ---
    "sfx_dodge_whoosh",
    "sfx_guard_block",
    "sfx_protect_intercept",
    "sfx_unit_ko",
    "sfx_medicine_use",
    "sfx_medicine_resist",
    "sfx_seal_resist",
    "sfx_immune_deflect",
    "sfx_poison_tick",
    "sfx_burn_tick",
    "sfx_daze_stun",
    "sfx_stealth_vanish",
    "sfx_pet_recall",
    "sfx_shenyou_revive",
    "sfx_cleanse_purify",
    "sfx_debuff_shred",
    // --- 6 Artifact Archetype SFX ---
    "sfx_artifact_bell",
    "sfx_artifact_mirror",
    "sfx_artifact_vessel",
    "sfx_artifact_drum",
    "sfx_artifact_weapon",
    "sfx_artifact_banner",
    // --- 4 Dedicated Pet Element / Special Skill SFX ---
    "sfx_pet_meteor_rock",
    "sfx_pet_dragon_rend",
    "sfx_pet_karma_duality",
    "sfx_pet_nirvana_ember",
    // --- 5 Weapon-Family Windup Swing SFX (covering all 10 weapons) ---
    "sfx_swing_sword_blade",
    "sfx_swing_spear_staff",
    "sfx_swing_fan_whip",
    "sfx_swing_hammer_axe",
    "sfx_swing_string_orb",
    // --- 4 Pet Realm Capture & Hourly Spawn SFX ---
    "sfx_capture_throw",
    "sfx_capture_success",
    "sfx_capture_fail",
    "sfx_hourly_spawn_gong",
    // --- 2 XianTier Star-Selection & 7★ 甲+ Burn Gong SFX ---
    "sfx_star_tier_select",
    "sfx_star_tier_jia_plus_gong",
];

/// Canonical VFX Blueprint ID -> primary Impact SFX ID (single source of truth across Studio & client).
pub fn resolve_vfx_sfx(vfx_id: &str) -> &'static str {
    match vfx_id {
        // Pet dedicated 3D VFX
        "vfx_pet_meteor_rock" => "sfx_pet_meteor_rock",
        "vfx_pet_dragon_rend" => "sfx_pet_dragon_rend",
        "vfx_pet_karma_duality" => "sfx_pet_karma_duality",
        "vfx_pet_nirvana_ember" => "sfx_pet_nirvana_ember",
        "vfx_pet_burn_aura" => "sfx_pet_burn_ignite",
        "vfx_capture_rope" => "sfx_capture_throw",
        "vfx_capture_orb_success" => "sfx_capture_success",
        "vfx_capture_orb_fail" => "sfx_capture_fail",
        "vfx_hourly_grade_halo" => "sfx_hourly_spawn_gong",
        // XianLife 仙工百艺
        "vfx_life_forge_jia" => "sfx_life_forge_hammer",
        "vfx_life_alchemy_double" => "sfx_life_alchemy_bell",
        "vfx_life_artifact_cast" => "sfx_life_artifact_resonate",
        "vfx_life_taming_guard" => "sfx_life_jia_celebrate",
        // 灵虚宫
        "vfx_seal_talisman" => "sfx_seal_talisman",
        "vfx_ice_freeze" => "sfx_ice_cage",
        "vfx_soul_maze" => "sfx_soul_chime",
        "vfx_lingxu_shigu" => "sfx_debuff_shred",
        "vfx_lingxu_chengxin" => "sfx_cleanse_purify",
        "vfx_lingxu_taiyi" => "sfx_thunder_strike",
        "vfx_passive_lingxu" => "sfx_buff_shield",
        // 天剑阁
        "vfx_triple_slash" => "sfx_triple_combo",
        "vfx_sword_rain" => "sfx_sword_rain",
        "vfx_tianjian_pierce_star" => "sfx_pierce_star",
        "vfx_tianjian_cangfeng" => "sfx_charge_focus",
        "vfx_tianjian_antiheal" => "sfx_antiheal_cut",
        "vfx_tianjian_counter" => "sfx_parry_counter",
        "vfx_passive_tianjian" => "sfx_crit_burst",
        // 玄雷殿
        "vfx_lightning_strike" | "vfx_passive_xuanlei" => "sfx_thunder_strike",
        "vfx_fire_lotus" | "vfx_xuanlei_karma_flame" => "sfx_fire_lotus",
        "vfx_xuanlei_mana_drain" => "sfx_mana_drain",
        "vfx_xuanlei_shield_break" => "sfx_shield_break",
        "vfx_xuanlei_spirit_focus" => "sfx_charge_focus",
        // 济世谷
        "vfx_heal_aura" | "vfx_jishi_shield_heal" => "sfx_heal_aura",
        "vfx_revive_lotus" => "sfx_revive_dew",
        "vfx_jishi_lotus_cleanse" => "sfx_cleanse_purify",
        "vfx_jishi_panshi" | "vfx_jishi_qiming" => "sfx_buff_shield",
        "vfx_jishi_phys_ward" => "sfx_phys_ward",
        "vfx_jishi_lotus_wrath" => "sfx_lotus_wave",
        "vfx_passive_jishi" => "sfx_shenyou_revive",
        // Persistent status VFX
        "vfx_buff_shield" | "vfx_buff_atk_def" => "sfx_buff_shield",
        "vfx_buff_burn" => "sfx_burn_tick",
        "vfx_buff_antiheal" => "sfx_antiheal_cut",
        _ => "sfx_hit_impact",
    }
}

/// Resolve weapon-family windup swing whoosh SFX covering all 10 Xianxia weapon types.
pub fn resolve_weapon_swing_sfx(weapon_family: &str) -> &'static str {
    match weapon_family.trim().to_ascii_lowercase().as_str() {
        "sword" | "blade" | "twin_blades" | "saber" | "dagger" | "tianjian" => {
            "sfx_swing_sword_blade"
        }
        "spear" | "staff" | "halberd" | "lance" | "polearm" => "sfx_swing_spear_staff",
        "fan" | "whip" | "ribbon" | "lingxu" => "sfx_swing_fan_whip",
        "hammer" | "axe" | "mace" | "heavy" | "golem" => "sfx_swing_hammer_axe",
        "qin" | "orb" | "pipa" | "harp" | "lantern" | "xuanlei" | "jishi" => {
            "sfx_swing_string_orb"
        }
        _ => "sfx_swing_sword_blade",
    }
}

/// Resolve artifact impact SFX across all 24 tactical artifacts grouped into 6 physical archetypes.
pub fn resolve_artifact_sfx(artifact_id: &str) -> &'static str {
    match artifact_id {
        // 1. Bell (钟铃)
        "art_xuanhuang_bell" | "art_suohun_bell" => "sfx_artifact_bell",
        // 2. Mirror / Shield / Jade Pendant (法镜玉盾)
        "art_liangyi_mirror" | "art_xuanjia_shield" | "art_hanyu_pendant" => "sfx_artifact_mirror",
        // 3. Vessel / Vase / Gourd / Chalice / Cup / Lotus (器皿宝瓶)
        "art_taiqing_vase"
        | "art_suxue_cup"
        | "art_ganlin_chalice"
        | "art_guixu_gourd"
        | "art_qingdi_lotus" => "sfx_artifact_vessel",
        // 4. War Drum (战鼓)
        "art_jinglei_drum" | "art_cangqiong_drum" => "sfx_artifact_drum",
        // 5. Offensive Weapon (进攻神兵)
        "art_guanri_cone" | "art_pojun_sword" | "art_lihuo_lamp" | "art_suiyue_hammer" => {
            "sfx_artifact_weapon"
        }
        // 6. Banner / Seal / Fan / Talisman (符印旌旗扇)
        "art_zhoutian_banner"
        | "art_chixiao_banner"
        | "art_fuyao_flag"
        | "art_fanhun_talisman"
        | "art_xuanshuang_seal"
        | "art_zhenyue_seal"
        | "art_chengfeng_seal"
        | "art_songfeng_fan" => "sfx_artifact_banner",
        _ => "sfx_artifact_cast",
    }
}

/// Resolve combat mechanism / status reaction SFX across all 16 core battlefield mechanisms.
pub fn resolve_mechanism_sfx(mech_key: &str) -> &'static str {
    match mech_key.trim().to_ascii_lowercase().as_str() {
        "dodge" | "evade" => "sfx_dodge_whoosh",
        "guard" | "defend" | "block" => "sfx_guard_block",
        "protect" | "intercept" => "sfx_protect_intercept",
        "ko" | "death" | "downed" => "sfx_unit_ko",
        "medicine_use" | "medicine" => "sfx_medicine_use",
        "medicine_resist" | "resist_medicine" => "sfx_medicine_resist",
        "seal_resist" | "resist_seal" => "sfx_seal_resist",
        "immune" | "immune_deflect" | "phys_immune" | "magic_immune" => "sfx_immune_deflect",
        "poison" | "poison_tick" => "sfx_poison_tick",
        "burn" | "burn_tick" | "pet_burn" => "sfx_burn_tick",
        "daze" | "dazed" | "stun" => "sfx_daze_stun",
        "stealth" | "stealth_vanish" => "sfx_stealth_vanish",
        "pet_recall" | "recall" => "sfx_pet_recall",
        "shenyou" | "blessed_revive" | "mercy_revive" => "sfx_shenyou_revive",
        "cleanse" | "purify" | "dispel" => "sfx_cleanse_purify",
        "debuff_shred" | "pdef_down" | "mdef_down" | "def_down_major" | "shigu" => {
            "sfx_debuff_shred"
        }
        _ => "sfx_hit_impact",
    }
}

/// Resolve a complete 3-beat combat soundscape (`windup_sfx -> impact_sfx -> tail_sfx`).
pub fn resolve_three_beat_audio(
    vfx_id: &str,
    weapon_family: Option<&str>,
    is_artifact: bool,
    artifact_id: Option<&str>,
    is_melee: bool,
) -> ThreeBeatAudioPlan {
    if is_artifact {
        let art = artifact_id.unwrap_or("");
        let impact = resolve_artifact_sfx(art);
        let tail = match impact {
            "sfx_artifact_bell" => Some("sfx_soul_chime"),
            "sfx_artifact_drum" => Some("sfx_buff_shield"),
            "sfx_artifact_vessel" => Some("sfx_heal_aura"),
            "sfx_artifact_mirror" => Some("sfx_phys_ward"),
            _ => Some("sfx_artifact_recharge"),
        };
        return ThreeBeatAudioPlan {
            windup_sfx: "sfx_artifact_cast",
            impact_sfx: impact,
            tail_sfx: tail,
        };
    }

    let impact = resolve_vfx_sfx(vfx_id);
    let windup = if is_melee
        || matches!(
            vfx_id,
            "vfx_triple_slash"
                | "vfx_tianjian_pierce_star"
                | "vfx_tianjian_antiheal"
                | "vfx_pet_dragon_rend"
        )
    {
        resolve_weapon_swing_sfx(weapon_family.unwrap_or("sword"))
    } else {
        "sfx_charge_focus"
    };

    let tail = match vfx_id {
        "vfx_fire_lotus" | "vfx_xuanlei_karma_flame" | "vfx_pet_burn_aura"
        | "vfx_pet_nirvana_ember" => Some("sfx_burn_tick"),
        "vfx_seal_talisman" | "vfx_soul_maze" | "vfx_ice_freeze" => Some("sfx_soul_chime"),
        "vfx_lingxu_chengxin" | "vfx_jishi_lotus_cleanse" => Some("sfx_cleanse_purify"),
        "vfx_revive_lotus" | "vfx_passive_jishi" => Some("sfx_shenyou_revive"),
        "vfx_lightning_strike" | "vfx_lingxu_taiyi" | "vfx_pet_meteor_rock" => {
            Some("sfx_artifact_drum")
        }
        "vfx_triple_slash" | "vfx_sword_rain" | "vfx_tianjian_pierce_star" => {
            Some("sfx_sword_slash")
        }
        "vfx_heal_aura" | "vfx_jishi_shield_heal" | "vfx_jishi_panshi" | "vfx_jishi_qiming"
        | "vfx_jishi_phys_ward" => Some("sfx_buff_shield"),
        _ => None,
    };

    ThreeBeatAudioPlan {
        windup_sfx: windup,
        impact_sfx: impact,
        tail_sfx: tail,
    }
}

/// Resolve procedural SFX blueprint ID for selecting or launching a star tier (`1..=7`).
pub const fn resolve_star_tier_sfx(star_u8: u8) -> &'static str {
    if star_u8 >= 7 {
        "sfx_star_tier_jia_plus_gong"
    } else {
        "sfx_star_tier_select"
    }
}
