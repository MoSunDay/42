//! Zero-filesystem, `wasm32-unknown-unknown`-compatible embedded declarative asset catalog
//! for 《仙盟问道》, mounting 100% of XianForge pure-text YAML/JSON blueprints.

use std::collections::{BTreeMap, BTreeSet};

use game_data::{GameData, Grade};
use xianforge_core::{
    analyze_map_connectivity, compile_procedural_blueprint, generate_xianmeng_ui_components,
    parse_json, parse_yaml, resolve_blueprint_in_memory, synthesize_audio_blueprint, AssetModel,
    AudioBuffer, MapData, Value,
};

#[derive(Debug, Clone, Copy)]
pub struct EmbeddedBlueprint {
    pub id: &'static str,
    pub group: &'static str,
    pub source: &'static str,
}

pub const VISUAL_BLUEPRINTS: &[EmbeddedBlueprint] = &[
    // --- Characters (5 playable heroes/dyes + 2 challenge boss variants) ---
    EmbeddedBlueprint { id: "hero_jianxiake", group: "characters", source: include_str!("../../../assets/characters/hero_jianxiake.yaml") },
    EmbeddedBlueprint { id: "hero_jianxiake_xuanwu", group: "characters", source: include_str!("../../../assets/characters/hero_jianxiake_xuanwu.yaml") },
    EmbeddedBlueprint { id: "hero_lingxugong", group: "characters", source: include_str!("../../../assets/characters/hero_lingxugong.yaml") },
    EmbeddedBlueprint { id: "hero_longtaizi", group: "characters", source: include_str!("../../../assets/characters/hero_longtaizi.yaml") },
    EmbeddedBlueprint { id: "hero_xuancaie", group: "characters", source: include_str!("../../../assets/characters/hero_xuancaie.yaml") },
    EmbeddedBlueprint { id: "boss_star_mansion", group: "characters", source: include_str!("../../../assets/characters/boss_star_mansion.yaml") },
    EmbeddedBlueprint { id: "boss_hexagram_sovereign", group: "characters", source: include_str!("../../../assets/characters/boss_hexagram_sovereign.yaml") },

    // --- Creatures / Summon Pets (5 pets + 1 dungeon boss variant) ---
    EmbeddedBlueprint { id: "pet_paopao", group: "creatures", source: include_str!("../../../assets/creatures/pet_paopao.yaml") },
    EmbeddedBlueprint { id: "pet_dahaigui", group: "creatures", source: include_str!("../../../assets/creatures/pet_dahaigui.yaml") },
    EmbeddedBlueprint { id: "pet_linghu", group: "creatures", source: include_str!("../../../assets/creatures/pet_linghu.yaml") },
    EmbeddedBlueprint { id: "pet_xiaoshenlong", group: "creatures", source: include_str!("../../../assets/creatures/pet_xiaoshenlong.yaml") },
    EmbeddedBlueprint { id: "mob_rune_golem", group: "creatures", source: include_str!("../../../assets/creatures/mob_rune_golem.yaml") },
    EmbeddedBlueprint { id: "boss_five_peaks_demon", group: "creatures", source: include_str!("../../../assets/creatures/boss_five_peaks_demon.yaml") },

    // --- Town & World NPCs (3) ---
    EmbeddedBlueprint { id: "npc_blacksmith", group: "npcs", source: include_str!("../../../assets/npcs/npc_blacksmith.yaml") },
    EmbeddedBlueprint { id: "npc_elder_taishang", group: "npcs", source: include_str!("../../../assets/npcs/npc_elder_taishang.yaml") },
    EmbeddedBlueprint { id: "npc_merchant", group: "npcs", source: include_str!("../../../assets/npcs/npc_merchant.yaml") },

    // --- Equipment Slots (6) ---
    EmbeddedBlueprint { id: "item_qingfeng_sword", group: "items", source: include_str!("../../../assets/items/item_qingfeng_sword.yaml") },
    EmbeddedBlueprint { id: "equip_xuanjia_helmet", group: "items", source: include_str!("../../../assets/items/equip_xuanjia_helmet.yaml") },
    EmbeddedBlueprint { id: "equip_tianxuan_armor", group: "items", source: include_str!("../../../assets/items/equip_tianxuan_armor.yaml") },
    EmbeddedBlueprint { id: "equip_lingzhu_necklace", group: "items", source: include_str!("../../../assets/items/equip_lingzhu_necklace.yaml") },
    EmbeddedBlueprint { id: "equip_liujin_belt", group: "items", source: include_str!("../../../assets/items/equip_liujin_belt.yaml") },
    EmbeddedBlueprint { id: "equip_liuyun_boots", group: "items", source: include_str!("../../../assets/items/equip_liuyun_boots.yaml") },

    // --- Gems (6), Enlightenment Stone (1), S-Grade Taixu Spirit Anchor Jade (1) ---
    EmbeddedBlueprint { id: "gem_chiyang", group: "items", source: include_str!("../../../assets/items/gem_chiyang.yaml") },
    EmbeddedBlueprint { id: "gem_xuanling", group: "items", source: include_str!("../../../assets/items/gem_xuanling.yaml") },
    EmbeddedBlueprint { id: "gem_xuantie", group: "items", source: include_str!("../../../assets/items/gem_xuantie.yaml") },
    EmbeddedBlueprint { id: "gem_biyu", group: "items", source: include_str!("../../../assets/items/gem_biyu.yaml") },
    EmbeddedBlueprint { id: "gem_liufeng", group: "items", source: include_str!("../../../assets/items/gem_liufeng.yaml") },
    EmbeddedBlueprint { id: "gem_changsheng", group: "items", source: include_str!("../../../assets/items/gem_changsheng.yaml") },
    EmbeddedBlueprint { id: "item_enlightenment_stone", group: "items", source: include_str!("../../../assets/items/item_enlightenment_stone.yaml") },
    EmbeddedBlueprint { id: "item_taixu_spirit_anchor_jade", group: "items", source: include_str!("../../../assets/items/item_taixu_spirit_anchor_jade.yaml") },

    // --- 24 Distinct Tactical Artifacts (12 original + 12 v2.1 incremental) ---
    EmbeddedBlueprint { id: "item_qingxu_vase", group: "items", source: include_str!("../../../assets/items/item_qingxu_vase.yaml") },
    EmbeddedBlueprint { id: "item_suxue_cup", group: "items", source: include_str!("../../../assets/items/item_suxue_cup.yaml") },
    EmbeddedBlueprint { id: "item_taiji_mirror", group: "items", source: include_str!("../../../assets/items/item_taiji_mirror.yaml") },
    EmbeddedBlueprint { id: "item_donghuang_bell", group: "items", source: include_str!("../../../assets/items/item_donghuang_bell.yaml") },
    EmbeddedBlueprint { id: "item_huanhun_gourd", group: "items", source: include_str!("../../../assets/items/item_huanhun_gourd.yaml") },
    EmbeddedBlueprint { id: "item_sihai_chalice", group: "items", source: include_str!("../../../assets/items/item_sihai_chalice.yaml") },
    EmbeddedBlueprint { id: "item_qingdi_lotus", group: "items", source: include_str!("../../../assets/items/item_qingdi_lotus.yaml") },
    EmbeddedBlueprint { id: "item_fanhun_talisman", group: "items", source: include_str!("../../../assets/items/item_fanhun_talisman.yaml") },
    EmbeddedBlueprint { id: "item_pojun_sword", group: "items", source: include_str!("../../../assets/items/item_pojun_sword.yaml") },
    EmbeddedBlueprint { id: "item_guanri_cone", group: "items", source: include_str!("../../../assets/items/item_guanri_cone.yaml") },
    EmbeddedBlueprint { id: "item_lihuo_lamp", group: "items", source: include_str!("../../../assets/items/item_lihuo_lamp.yaml") },
    EmbeddedBlueprint { id: "item_chixiao_banner", group: "items", source: include_str!("../../../assets/items/item_chixiao_banner.yaml") },
    EmbeddedBlueprint { id: "item_shehun_bell", group: "items", source: include_str!("../../../assets/items/item_shehun_bell.yaml") },
    EmbeddedBlueprint { id: "item_yuqing_pendant", group: "items", source: include_str!("../../../assets/items/item_yuqing_pendant.yaml") },
    EmbeddedBlueprint { id: "item_songfeng_fan", group: "items", source: include_str!("../../../assets/items/item_songfeng_fan.yaml") },
    EmbeddedBlueprint { id: "item_jinglei_drum", group: "items", source: include_str!("../../../assets/items/item_jinglei_drum.yaml") },
    EmbeddedBlueprint { id: "item_liuyun_boots_seal", group: "items", source: include_str!("../../../assets/items/item_liuyun_boots_seal.yaml") },
    EmbeddedBlueprint { id: "item_ningzhi_ice_seal", group: "items", source: include_str!("../../../assets/items/item_ningzhi_ice_seal.yaml") },
    EmbeddedBlueprint { id: "item_fuyao_flag", group: "items", source: include_str!("../../../assets/items/item_fuyao_flag.yaml") },
    EmbeddedBlueprint { id: "item_manhuang_drum", group: "items", source: include_str!("../../../assets/items/item_manhuang_drum.yaml") },
    EmbeddedBlueprint { id: "item_zhenyue_seal", group: "items", source: include_str!("../../../assets/items/item_zhenyue_seal.yaml") },
    EmbeddedBlueprint { id: "item_xuanjia_shield", group: "items", source: include_str!("../../../assets/items/item_xuanjia_shield.yaml") },
    EmbeddedBlueprint { id: "item_suiyue_hammer", group: "items", source: include_str!("../../../assets/items/item_suiyue_hammer.yaml") },
    EmbeddedBlueprint { id: "item_zhoutian_banner", group: "items", source: include_str!("../../../assets/items/item_zhoutian_banner.yaml") },

    // --- 4 Medicine Categories (supporting dynamic C/B/A/S rarity frame tinting) ---
    EmbeddedBlueprint { id: "item_med_heal", group: "items", source: include_str!("../../../assets/items/item_med_heal.yaml") },
    EmbeddedBlueprint { id: "item_med_mp", group: "items", source: include_str!("../../../assets/items/item_med_mp.yaml") },
    EmbeddedBlueprint { id: "item_med_cleanse_seal", group: "items", source: include_str!("../../../assets/items/item_med_cleanse_seal.yaml") },
    EmbeddedBlueprint { id: "item_med_cleanse_debuff", group: "items", source: include_str!("../../../assets/items/item_med_cleanse_debuff.yaml") },

    // --- Economy / Currency / Prop Items (4) ---
    EmbeddedBlueprint { id: "item_gold_ingot", group: "items", source: include_str!("../../../assets/items/item_gold_ingot.yaml") },
    EmbeddedBlueprint { id: "item_jade_pendant", group: "items", source: include_str!("../../../assets/items/item_jade_pendant.yaml") },
    EmbeddedBlueprint { id: "item_spirit_crystal", group: "items", source: include_str!("../../../assets/items/item_spirit_crystal.yaml") },
    EmbeddedBlueprint { id: "item_treasure_chest", group: "items", source: include_str!("../../../assets/items/item_treasure_chest.yaml") },

    // --- 20 Scene Landmarks & Terrain Tiles ---
    EmbeddedBlueprint { id: "scene_changan_pavilion", group: "scenes", source: include_str!("../../../assets/scenes/scene_changan_pavilion.yaml") },
    EmbeddedBlueprint { id: "scene_guild_banner", group: "scenes", source: include_str!("../../../assets/scenes/scene_guild_banner.yaml") },
    EmbeddedBlueprint { id: "scene_guild_statue", group: "scenes", source: include_str!("../../../assets/scenes/scene_guild_statue.yaml") },
    EmbeddedBlueprint { id: "scene_huoshan_lava_altar", group: "scenes", source: include_str!("../../../assets/scenes/scene_huoshan_lava_altar.yaml") },
    EmbeddedBlueprint { id: "scene_jianzhong_stele", group: "scenes", source: include_str!("../../../assets/scenes/scene_jianzhong_stele.yaml") },
    EmbeddedBlueprint { id: "scene_kunlun_ice_altar", group: "scenes", source: include_str!("../../../assets/scenes/scene_kunlun_ice_altar.yaml") },
    EmbeddedBlueprint { id: "scene_lantern_post", group: "scenes", source: include_str!("../../../assets/scenes/scene_lantern_post.yaml") },
    EmbeddedBlueprint { id: "scene_leize_thunder_pillar", group: "scenes", source: include_str!("../../../assets/scenes/scene_leize_thunder_pillar.yaml") },
    EmbeddedBlueprint { id: "scene_longgong_coral", group: "scenes", source: include_str!("../../../assets/scenes/scene_longgong_coral.yaml") },
    EmbeddedBlueprint { id: "scene_market_stall", group: "scenes", source: include_str!("../../../assets/scenes/scene_market_stall.yaml") },
    EmbeddedBlueprint { id: "scene_mozhu_bamboo", group: "scenes", source: include_str!("../../../assets/scenes/scene_mozhu_bamboo.yaml") },
    EmbeddedBlueprint { id: "scene_peach_tree", group: "scenes", source: include_str!("../../../assets/scenes/scene_peach_tree.yaml") },
    EmbeddedBlueprint { id: "scene_portal", group: "scenes", source: include_str!("../../../assets/scenes/scene_portal.yaml") },
    EmbeddedBlueprint { id: "scene_tile_flagstone", group: "scenes", source: include_str!("../../../assets/scenes/scene_tile_flagstone.yaml") },
    EmbeddedBlueprint { id: "scene_tile_grass_jade", group: "scenes", source: include_str!("../../../assets/scenes/scene_tile_grass_jade.yaml") },
    EmbeddedBlueprint { id: "scene_tile_kunlun_frost", group: "scenes", source: include_str!("../../../assets/scenes/scene_tile_kunlun_frost.yaml") },
    EmbeddedBlueprint { id: "scene_tile_longgong_sea", group: "scenes", source: include_str!("../../../assets/scenes/scene_tile_longgong_sea.yaml") },
    EmbeddedBlueprint { id: "scene_tile_volcanic_obsidian", group: "scenes", source: include_str!("../../../assets/scenes/scene_tile_volcanic_obsidian.yaml") },
    EmbeddedBlueprint { id: "scene_yaowang_furnace", group: "scenes", source: include_str!("../../../assets/scenes/scene_yaowang_furnace.yaml") },
    EmbeddedBlueprint { id: "scene_youming_rift_altar", group: "scenes", source: include_str!("../../../assets/scenes/scene_youming_rift_altar.yaml") },

    // --- 13 Battle Skill & Buff VFX ---
    EmbeddedBlueprint { id: "vfx_buff_antiheal", group: "vfx", source: include_str!("../../../assets/vfx/vfx_buff_antiheal.yaml") },
    EmbeddedBlueprint { id: "vfx_buff_atk_def", group: "vfx", source: include_str!("../../../assets/vfx/vfx_buff_atk_def.yaml") },
    EmbeddedBlueprint { id: "vfx_buff_burn", group: "vfx", source: include_str!("../../../assets/vfx/vfx_buff_burn.yaml") },
    EmbeddedBlueprint { id: "vfx_buff_shield", group: "vfx", source: include_str!("../../../assets/vfx/vfx_buff_shield.yaml") },
    EmbeddedBlueprint { id: "vfx_fire_lotus", group: "vfx", source: include_str!("../../../assets/vfx/vfx_fire_lotus.yaml") },
    EmbeddedBlueprint { id: "vfx_heal_aura", group: "vfx", source: include_str!("../../../assets/vfx/vfx_heal_aura.yaml") },
    EmbeddedBlueprint { id: "vfx_ice_freeze", group: "vfx", source: include_str!("../../../assets/vfx/vfx_ice_freeze.yaml") },
    EmbeddedBlueprint { id: "vfx_lightning_strike", group: "vfx", source: include_str!("../../../assets/vfx/vfx_lightning_strike.yaml") },
    EmbeddedBlueprint { id: "vfx_revive_lotus", group: "vfx", source: include_str!("../../../assets/vfx/vfx_revive_lotus.yaml") },
    EmbeddedBlueprint { id: "vfx_seal_talisman", group: "vfx", source: include_str!("../../../assets/vfx/vfx_seal_talisman.yaml") },
    EmbeddedBlueprint { id: "vfx_soul_maze", group: "vfx", source: include_str!("../../../assets/vfx/vfx_soul_maze.yaml") },
    EmbeddedBlueprint { id: "vfx_sword_rain", group: "vfx", source: include_str!("../../../assets/vfx/vfx_sword_rain.yaml") },
    EmbeddedBlueprint { id: "vfx_triple_slash", group: "vfx", source: include_str!("../../../assets/vfx/vfx_triple_slash.yaml") },
];

pub const MAP_BLUEPRINTS: &[EmbeddedBlueprint] = &[
    // 5 Safe Zones
    EmbeddedBlueprint { id: "map_changan_city", group: "maps", source: include_str!("../../../assets/maps/map_changan_city.json") },
    EmbeddedBlueprint { id: "map_qingqiu_taolin", group: "maps", source: include_str!("../../../assets/maps/map_qingqiu_taolin.json") },
    EmbeddedBlueprint { id: "map_baicao_valley", group: "maps", source: include_str!("../../../assets/maps/map_baicao_valley.json") },
    EmbeddedBlueprint { id: "map_mozhu_manor", group: "maps", source: include_str!("../../../assets/maps/map_mozhu_manor.json") },
    EmbeddedBlueprint { id: "map_canglan_palace", group: "maps", source: include_str!("../../../assets/maps/map_canglan_palace.json") },
    // 5 Conquerable Open-PVP Zones (50%)
    EmbeddedBlueprint { id: "map_jianzhong_pvp", group: "maps", source: include_str!("../../../assets/maps/map_jianzhong_pvp.json") },
    EmbeddedBlueprint { id: "map_leize_pvp", group: "maps", source: include_str!("../../../assets/maps/map_leize_pvp.json") },
    EmbeddedBlueprint { id: "map_kunlun_pvp", group: "maps", source: include_str!("../../../assets/maps/map_kunlun_pvp.json") },
    EmbeddedBlueprint { id: "map_huoshan_pvp", group: "maps", source: include_str!("../../../assets/maps/map_huoshan_pvp.json") },
    EmbeddedBlueprint { id: "map_youming_pvp", group: "maps", source: include_str!("../../../assets/maps/map_youming_pvp.json") },
];

pub const AUDIO_BLUEPRINTS: &[EmbeddedBlueprint] = &[
    // 7 Procedural BGM Blueprints
    EmbeddedBlueprint { id: "bgm_changan_city", group: "bgm", source: include_str!("../../../assets/audio/bgm/bgm_changan_city.yaml") },
    EmbeddedBlueprint { id: "bgm_guild_war_battle", group: "bgm", source: include_str!("../../../assets/audio/bgm/bgm_guild_war_battle.yaml") },
    EmbeddedBlueprint { id: "bgm_jianzhong_leize", group: "bgm", source: include_str!("../../../assets/audio/bgm/bgm_jianzhong_leize.yaml") },
    EmbeddedBlueprint { id: "bgm_kunlun_huoshan", group: "bgm", source: include_str!("../../../assets/audio/bgm/bgm_kunlun_huoshan.yaml") },
    EmbeddedBlueprint { id: "bgm_longgong_palace", group: "bgm", source: include_str!("../../../assets/audio/bgm/bgm_longgong_palace.yaml") },
    EmbeddedBlueprint { id: "bgm_mozhu_manor", group: "bgm", source: include_str!("../../../assets/audio/bgm/bgm_mozhu_manor.yaml") },
    EmbeddedBlueprint { id: "bgm_taolin_yaowang", group: "bgm", source: include_str!("../../../assets/audio/bgm/bgm_taolin_yaowang.yaml") },
    // 18 Procedural SFX Blueprints
    EmbeddedBlueprint { id: "sfx_artifact_cast", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_artifact_cast.yaml") },
    EmbeddedBlueprint { id: "sfx_artifact_recharge", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_artifact_recharge.yaml") },
    EmbeddedBlueprint { id: "sfx_auction_deal", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_auction_deal.yaml") },
    EmbeddedBlueprint { id: "sfx_buff_shield", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_buff_shield.yaml") },
    EmbeddedBlueprint { id: "sfx_crit_burst", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_crit_burst.yaml") },
    EmbeddedBlueprint { id: "sfx_fire_lotus", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_fire_lotus.yaml") },
    EmbeddedBlueprint { id: "sfx_heal_aura", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_heal_aura.yaml") },
    EmbeddedBlueprint { id: "sfx_hit_impact", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_hit_impact.yaml") },
    EmbeddedBlueprint { id: "sfx_potential_destroy", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_potential_destroy.yaml") },
    EmbeddedBlueprint { id: "sfx_potential_ignite", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_potential_ignite.yaml") },
    EmbeddedBlueprint { id: "sfx_revive_dew", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_revive_dew.yaml") },
    EmbeddedBlueprint { id: "sfx_seal_talisman", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_seal_talisman.yaml") },
    EmbeddedBlueprint { id: "sfx_sword_rain", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_sword_rain.yaml") },
    EmbeddedBlueprint { id: "sfx_sword_slash", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_sword_slash.yaml") },
    EmbeddedBlueprint { id: "sfx_taixu_jade_renew", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_taixu_jade_renew.yaml") },
    EmbeddedBlueprint { id: "sfx_thunder_strike", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_thunder_strike.yaml") },
    EmbeddedBlueprint { id: "sfx_trade_blocked", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_trade_blocked.yaml") },
    EmbeddedBlueprint { id: "sfx_ui_jade_click", group: "sfx", source: include_str!("../../../assets/audio/sfx/sfx_ui_jade_click.yaml") },
];

/// Summary statistics emitted by `AssetCatalog::validate_against_game_data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetCoverageReport {
    pub visual_blueprints: usize,
    pub map_blueprints: usize,
    pub audio_blueprints: usize,
    pub ui_components: usize,
    pub embedded_text_bytes: usize,
    pub classes_verified: usize,
    pub skills_vfx_verified: usize,
    pub pets_verified: usize,
    pub equipment_slots_verified: usize,
    pub gems_verified: usize,
    pub medicines_verified: usize,
    pub distinct_medicine_blueprints: usize,
    pub artifacts_verified: usize,
    pub distinct_artifact_blueprints: usize,
    pub maps_verified: usize,
    pub boss_variants_verified: usize,
    pub vfx_verified: usize,
    pub bgm_verified: usize,
    pub sfx_verified: usize,
}

/// Pure-memory catalog of all declarative visual, map, and audio blueprints.
#[derive(Debug, Clone)]
pub struct AssetCatalog {
    visuals: BTreeMap<String, Value>,
    maps: BTreeMap<String, String>,
    audios: BTreeMap<String, Value>,
}

impl AssetCatalog {
    /// Construct an `AssetCatalog` from raw `(id -> source text)` maps (e.g. from a streamed single-file `BlueprintBundle`).
    pub fn from_raw_maps(
        visual_sources: &BTreeMap<String, String>,
        map_sources: &BTreeMap<String, String>,
        audio_sources: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let mut visuals = BTreeMap::new();
        for (id, src) in visual_sources {
            let val = parse_yaml(src)
                .map_err(|e| format!("Failed parsing visual blueprint '{id}': {e}"))?;
            visuals.insert(id.clone(), val);
        }
        let mut maps = BTreeMap::new();
        for (id, src) in map_sources {
            let _ = parse_json(src)
                .map_err(|e| format!("Failed parsing map blueprint '{id}': {e}"))?;
            maps.insert(id.clone(), src.clone());
        }
        let mut audios = BTreeMap::new();
        for (id, src) in audio_sources {
            let val = parse_yaml(src)
                .map_err(|e| format!("Failed parsing audio blueprint '{id}': {e}"))?;
            audios.insert(id.clone(), val);
        }
        Ok(Self { visuals, maps, audios })
    }

    /// Parse and index all compile-time embedded pure-text blueprints (zero filesystem IO).
    pub fn load_embedded() -> Result<Self, String> {
        let mut visuals = BTreeMap::new();
        for entry in VISUAL_BLUEPRINTS {
            let val = parse_yaml(entry.source)
                .map_err(|e| format!("Failed parsing visual blueprint '{}': {e}", entry.id))?;
            let declared_id = val.get_str("id", "");
            if declared_id != entry.id {
                return Err(format!(
                    "Visual blueprint id mismatch: manifest='{}' vs yaml='{}'",
                    entry.id, declared_id
                ));
            }
            visuals.insert(entry.id.to_string(), val);
        }

        let mut maps = BTreeMap::new();
        for entry in MAP_BLUEPRINTS {
            let val = parse_json(entry.source)
                .map_err(|e| format!("Failed parsing map blueprint '{}': {e}", entry.id))?;
            let declared_id = val.get_str("id", "");
            if declared_id != entry.id {
                return Err(format!(
                    "Map blueprint id mismatch: manifest='{}' vs json='{}'",
                    entry.id, declared_id
                ));
            }
            maps.insert(entry.id.to_string(), entry.source.to_string());
        }

        let mut audios = BTreeMap::new();
        for entry in AUDIO_BLUEPRINTS {
            let val = parse_yaml(entry.source)
                .map_err(|e| format!("Failed parsing audio blueprint '{}': {e}", entry.id))?;
            let declared_id = val.get_str("id", "");
            if declared_id != entry.id {
                return Err(format!(
                    "Audio blueprint id mismatch: manifest='{}' vs yaml='{}'",
                    entry.id, declared_id
                ));
            }
            audios.insert(entry.id.to_string(), val);
        }

        Ok(Self { visuals, maps, audios })
    }

    /// Total raw uncompressed UTF-8 byte footprint of all embedded blueprints.
    pub fn total_embedded_bytes() -> usize {
        VISUAL_BLUEPRINTS.iter().map(|b| b.source.len()).sum::<usize>()
            + MAP_BLUEPRINTS.iter().map(|b| b.source.len()).sum::<usize>()
            + AUDIO_BLUEPRINTS.iter().map(|b| b.source.len()).sum::<usize>()
    }

    pub fn has_visual(&self, id: &str) -> bool {
        self.visuals.contains_key(id)
    }

    pub fn has_map(&self, id: &str) -> bool {
        self.maps.contains_key(id)
    }

    pub fn has_audio(&self, id: &str) -> bool {
        self.audios.contains_key(id)
    }

    pub fn visual_ids(&self) -> impl Iterator<Item = &str> {
        self.visuals.keys().map(|s| s.as_str())
    }

    pub fn map_ids(&self) -> impl Iterator<Item = &str> {
        self.maps.keys().map(|s| s.as_str())
    }

    pub fn audio_ids(&self) -> impl Iterator<Item = &str> {
        self.audios.keys().map(|s| s.as_str())
    }

    pub fn resolve_visual(&self, id: &str) -> Result<Value, String> {
        resolve_blueprint_in_memory(id, &self.visuals)
    }

    /// Resolve `extends` / `dye_preset` and compile into a procedural 3D->2.5D `AssetModel`.
    pub fn compile_visual(&self, id: &str) -> Result<AssetModel, String> {
        let resolved = self.resolve_visual(id)?;
        compile_procedural_blueprint(&resolved)
    }

    /// Compile an item/medicine blueprint while overriding its rarity frame tag (`grade_c`..`grade_s`).
    pub fn compile_visual_with_grade(&self, id: &str, grade: Grade) -> Result<AssetModel, String> {
        let mut resolved = self.resolve_visual(id)?;
        let rarity_tag = match grade {
            Grade::C => "grade_c",
            Grade::B => "grade_b",
            Grade::A => "grade_a",
            Grade::S => "grade_s",
        };
        resolved.set_path("item.rarity", Value::Str(rarity_tag.to_string()))?;
        compile_procedural_blueprint(&resolved)
    }

    pub fn load_map(&self, map_grid_id: &str) -> Result<MapData, String> {
        let raw = self
            .maps
            .get(map_grid_id)
            .ok_or_else(|| format!("Map grid blueprint not found: '{map_grid_id}'"))?;
        let val = parse_json(raw)?;
        MapData::from_value(&val)
    }

    pub fn get_audio_blueprint(&self, id: &str) -> Option<&Value> {
        self.audios.get(id)
    }

    pub fn synthesize_audio(&self, id: &str, variant_seed: u64) -> Result<AudioBuffer, String> {
        let bp = self
            .audios
            .get(id)
            .ok_or_else(|| format!("Audio blueprint not found: '{id}'"))?;
        synthesize_audio_blueprint(bp, variant_seed)
    }

    /// Canonical derived challenge-boss blueprint for daily challenge activities.
    pub fn boss_asset_id_for_activity(activity_id: &str) -> Option<&'static str> {
        match activity_id {
            "star_mansions" => Some("boss_star_mansion"),
            "hexagram_trials" => Some("boss_hexagram_sovereign"),
            "five_peaks_purge" => Some("boss_five_peaks_demon"),
            _ => None,
        }
    }

    /// Cross-validate 100% of `GameData` asset references against embedded declarative blueprints.
    /// Zero broken links, zero duplicate artifact placeholders, valid walkability grids on all 10 maps.
    pub fn validate_against_game_data(&self, data: &GameData) -> Result<AssetCoverageReport, Vec<String>> {
        let mut errors = Vec::new();
        let mut skills_vfx_verified = 0usize;

        // 1. 4 Classes & all skill VFX
        for cls in &data.classes.classes {
            if !self.has_visual(&cls.hero_asset_id) {
                errors.push(format!("Class {:?} missing hero_asset_id '{}'", cls.id, cls.hero_asset_id));
            }
            for sk in &cls.skills {
                if !self.has_visual(&sk.vfx_asset_id) {
                    errors.push(format!("Skill '{}' missing vfx_asset_id '{}'", sk.id, sk.vfx_asset_id));
                } else {
                    skills_vfx_verified += 1;
                }
            }
        }

        // 2. 5 Summon Pet Archetypes
        for pet in &data.pets.archetypes {
            if !self.has_visual(&pet.asset_id) {
                errors.push(format!("Pet '{}' missing asset_id '{}'", pet.id, pet.asset_id));
            }
        }

        // 3. 6 Equipment Slots
        for slot in &data.equipment.slots {
            if !self.has_visual(&slot.asset_id) {
                errors.push(format!("Equipment slot {:?} missing asset_id '{}'", slot.slot, slot.asset_id));
            }
        }

        // 4. 6 Gems + S-grade Taixu Spirit Anchor Jade + Enlightenment Stone
        for gem in &data.gems.gems {
            if !self.has_visual(&gem.asset_id) {
                errors.push(format!("Gem '{}' missing asset_id '{}'", gem.id, gem.asset_id));
            }
        }
        if !self.has_visual(&data.gems.spirit_anchor_jade.asset_id) {
            errors.push(format!(
                "Spirit Anchor Jade missing asset_id '{}'",
                data.gems.spirit_anchor_jade.asset_id
            ));
        }
        if !self.has_visual(&data.enlightenment.stone_asset_id) {
            errors.push(format!(
                "Enlightenment stone missing asset_id '{}'",
                data.enlightenment.stone_asset_id
            ));
        }

        // 5. 4 Medicine Categories (all 9 medicine entries must point to valid dedicated medicine blueprints)
        let mut med_assets = BTreeSet::new();
        for med in &data.medicines.medicines {
            if !self.has_visual(&med.asset_id) {
                errors.push(format!("Medicine '{}' missing asset_id '{}'", med.id, med.asset_id));
            } else {
                med_assets.insert(med.asset_id.clone());
            }
        }
        if med_assets.len() < 4 {
            errors.push(format!(
                "Expected 4 distinct medicine category blueprints, found {}",
                med_assets.len()
            ));
        }

        // 6. All 24 Tactical Artifacts must resolve to 24 DISTINCT visual blueprints
        let mut art_assets = BTreeSet::new();
        for art in &data.artifacts.artifacts {
            if !self.has_visual(&art.asset_id) {
                errors.push(format!("Artifact '{}' missing asset_id '{}'", art.id, art.asset_id));
            } else if !art_assets.insert(art.asset_id.clone()) {
                errors.push(format!(
                    "Artifact '{}' reuses duplicate asset_id '{}' (each of 24 artifacts must have its own blueprint)",
                    art.id, art.asset_id
                ));
            }
        }

        // 7. All 10 World Maps (grid JSON, connectivity, props, portals, landmarks, BGM)
        for map_spec in &data.maps.maps {
            if !self.has_audio(&map_spec.bgm_asset_id) {
                errors.push(format!("Map '{}' missing bgm_asset_id '{}'", map_spec.id, map_spec.bgm_asset_id));
            }
            for lm in &map_spec.landmark_asset_ids {
                if !self.has_visual(lm) {
                    errors.push(format!("Map '{}' missing landmark_asset_id '{}'", map_spec.id, lm));
                }
            }
            match self.load_map(&map_spec.map_grid_id) {
                Ok(mdata) => {
                    let expected_zone = if map_spec.is_pvp { "pvp" } else { "safe" };
                    if mdata.zone_type != expected_zone {
                        errors.push(format!(
                            "Map '{}' grid '{}' zone_type='{}' mismatches maps.toml is_pvp={}",
                            map_spec.id, map_spec.map_grid_id, mdata.zone_type, map_spec.is_pvp
                        ));
                    }
                    if mdata.bgm != map_spec.bgm_asset_id {
                        errors.push(format!(
                            "Map '{}' grid '{}' bgm='{}' mismatches maps.toml bgm_asset_id='{}'",
                            map_spec.id, map_spec.map_grid_id, mdata.bgm, map_spec.bgm_asset_id
                        ));
                    }
                    let conn = analyze_map_connectivity(&mdata);
                    if !conn.errors.is_empty() {
                        errors.push(format!(
                            "Map '{}' grid '{}' connectivity errors: {:?}",
                            map_spec.id, map_spec.map_grid_id, conn.errors
                        ));
                    }
                    if conn.islands != 1 {
                        errors.push(format!(
                            "Map '{}' grid '{}' has {} disconnected walkable islands (expected 1)",
                            map_spec.id, map_spec.map_grid_id, conn.islands
                        ));
                    }
                    for prop in &mdata.props {
                        if !self.has_visual(&prop.asset_id) {
                            errors.push(format!(
                                "Map '{}' grid '{}' prop '{}' references unknown asset_id '{}'",
                                map_spec.id, map_spec.map_grid_id, prop.label, prop.asset_id
                            ));
                        }
                    }
                    for mk in &mdata.markers {
                        if !mdata.is_walkable(mk.x, mk.y) {
                            errors.push(format!(
                                "Map '{}' grid '{}' marker '{}' ({}) at ({},{}) sits on blocked cell",
                                map_spec.id, map_spec.map_grid_id, mk.label, mk.kind, mk.x, mk.y
                            ));
                        }
                        if mk.kind == "portal" && !self.has_map(&mk.target_map) {
                            errors.push(format!(
                                "Map '{}' grid '{}' portal '{}' points to unknown target_map '{}'",
                                map_spec.id, map_spec.map_grid_id, mk.label, mk.target_map
                            ));
                        }
                    }
                }
                Err(e) => {
                    errors.push(format!("Map '{}' failed loading grid '{}': {e}", map_spec.id, map_spec.map_grid_id));
                }
            }
        }

        // 8. 3 Derived Challenge Boss Variants
        let boss_ids = ["boss_star_mansion", "boss_hexagram_sovereign", "boss_five_peaks_demon"];
        for bid in boss_ids {
            if !self.has_visual(bid) {
                errors.push(format!("Missing challenge boss blueprint '{bid}'"));
            }
        }

        if !errors.is_empty() {
            return Err(errors);
        }

        let vfx_verified = VISUAL_BLUEPRINTS.iter().filter(|b| b.group == "vfx").count();
        let bgm_verified = AUDIO_BLUEPRINTS.iter().filter(|b| b.group == "bgm").count();
        let sfx_verified = AUDIO_BLUEPRINTS.iter().filter(|b| b.group == "sfx").count();
        let ui_components = generate_xianmeng_ui_components().len();

        Ok(AssetCoverageReport {
            visual_blueprints: self.visuals.len(),
            map_blueprints: self.maps.len(),
            audio_blueprints: self.audios.len(),
            ui_components,
            embedded_text_bytes: Self::total_embedded_bytes(),
            classes_verified: data.classes.classes.len(),
            skills_vfx_verified,
            pets_verified: data.pets.archetypes.len(),
            equipment_slots_verified: data.equipment.slots.len(),
            gems_verified: data.gems.gems.len(),
            medicines_verified: data.medicines.medicines.len(),
            distinct_medicine_blueprints: med_assets.len(),
            artifacts_verified: data.artifacts.artifacts.len(),
            distinct_artifact_blueprints: art_assets.len(),
            maps_verified: data.maps.maps.len(),
            boss_variants_verified: boss_ids.len(),
            vfx_verified,
            bgm_verified,
            sfx_verified,
        })
    }
}
