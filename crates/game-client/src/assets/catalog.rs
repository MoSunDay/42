//! Zero-filesystem, `wasm32-unknown-unknown`-compatible embedded declarative asset catalog
//! for 《仙盟斩道》, mounting 100% of XianForge pure-text YAML/JSON blueprints.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use game_data::Grade;
use xianforge_core::{
    compile_procedural_blueprint,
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
    // --- Characters (2 gender-neutral wanderer plain bodies + 5 legacy heroes + 2 challenge boss variants) ---
    EmbeddedBlueprint { id: "hero_plain_male", group: "characters", source: include_str!("../../../../assets/characters/hero_plain_male.yaml") },
    EmbeddedBlueprint { id: "hero_plain_female", group: "characters", source: include_str!("../../../../assets/characters/hero_plain_female.yaml") },
    EmbeddedBlueprint { id: "hero_jianxiake", group: "characters", source: include_str!("../../../../assets/characters/hero_jianxiake.yaml") },
    EmbeddedBlueprint { id: "hero_jianxiake_xuanwu", group: "characters", source: include_str!("../../../../assets/characters/hero_jianxiake_xuanwu.yaml") },
    EmbeddedBlueprint { id: "hero_lingxugong", group: "characters", source: include_str!("../../../../assets/characters/hero_lingxugong.yaml") },
    EmbeddedBlueprint { id: "hero_longtaizi", group: "characters", source: include_str!("../../../../assets/characters/hero_longtaizi.yaml") },
    EmbeddedBlueprint { id: "hero_xuancaie", group: "characters", source: include_str!("../../../../assets/characters/hero_xuancaie.yaml") },
    EmbeddedBlueprint { id: "boss_star_mansion", group: "characters", source: include_str!("../../../../assets/characters/boss_star_mansion.yaml") },
    EmbeddedBlueprint { id: "boss_hexagram_sovereign", group: "characters", source: include_str!("../../../../assets/characters/boss_hexagram_sovereign.yaml") },

    // --- Creatures / Summon Pets (5 pets + 1 dungeon boss variant) ---
    EmbeddedBlueprint { id: "pet_paopao", group: "creatures", source: include_str!("../../../../assets/creatures/pet_paopao.yaml") },
    EmbeddedBlueprint { id: "pet_dahaigui", group: "creatures", source: include_str!("../../../../assets/creatures/pet_dahaigui.yaml") },
    EmbeddedBlueprint { id: "pet_linghu", group: "creatures", source: include_str!("../../../../assets/creatures/pet_linghu.yaml") },
    EmbeddedBlueprint { id: "pet_xiaoshenlong", group: "creatures", source: include_str!("../../../../assets/creatures/pet_xiaoshenlong.yaml") },
    EmbeddedBlueprint { id: "mob_rune_golem", group: "creatures", source: include_str!("../../../../assets/creatures/mob_rune_golem.yaml") },
    EmbeddedBlueprint { id: "boss_five_peaks_demon", group: "creatures", source: include_str!("../../../../assets/creatures/boss_five_peaks_demon.yaml") },

    // --- Xianxia Mounts (4) ---
    EmbeddedBlueprint { id: "mount_flying_sword", group: "mounts", source: include_str!("../../../../assets/mounts/mount_flying_sword.yaml") },
    EmbeddedBlueprint { id: "mount_spirit_gourd", group: "mounts", source: include_str!("../../../../assets/mounts/mount_spirit_gourd.yaml") },
    EmbeddedBlueprint { id: "mount_cloud_crane", group: "mounts", source: include_str!("../../../../assets/mounts/mount_cloud_crane.yaml") },
    EmbeddedBlueprint { id: "mount_jade_qilin", group: "mounts", source: include_str!("../../../../assets/mounts/mount_jade_qilin.yaml") },

    // --- Town & World NPCs (3) ---
    EmbeddedBlueprint { id: "npc_blacksmith", group: "npcs", source: include_str!("../../../../assets/npcs/npc_blacksmith.yaml") },
    EmbeddedBlueprint { id: "npc_elder_taishang", group: "npcs", source: include_str!("../../../../assets/npcs/npc_elder_taishang.yaml") },
    EmbeddedBlueprint { id: "npc_merchant", group: "npcs", source: include_str!("../../../../assets/npcs/npc_merchant.yaml") },

    // --- 45 Scene Landmarks, Guofeng Architecture, Nature Biomes & Terrain Tiles ---
    EmbeddedBlueprint { id: "scene_bell_tower", group: "scenes", source: include_str!("../../../../assets/scenes/scene_bell_tower.yaml") },
    EmbeddedBlueprint { id: "scene_bone_gate", group: "scenes", source: include_str!("../../../../assets/scenes/scene_bone_gate.yaml") },
    EmbeddedBlueprint { id: "scene_brazier_fire", group: "scenes", source: include_str!("../../../../assets/scenes/scene_brazier_fire.yaml") },
    EmbeddedBlueprint { id: "scene_changan_pavilion", group: "scenes", source: include_str!("../../../../assets/scenes/scene_changan_pavilion.yaml") },
    EmbeddedBlueprint { id: "scene_city_gate", group: "scenes", source: include_str!("../../../../assets/scenes/scene_city_gate.yaml") },
    EmbeddedBlueprint { id: "scene_city_wall", group: "scenes", source: include_str!("../../../../assets/scenes/scene_city_wall.yaml") },
    EmbeddedBlueprint { id: "scene_crystal_cluster", group: "scenes", source: include_str!("../../../../assets/scenes/scene_crystal_cluster.yaml") },
    EmbeddedBlueprint { id: "scene_dead_tree", group: "scenes", source: include_str!("../../../../assets/scenes/scene_dead_tree.yaml") },
    EmbeddedBlueprint { id: "scene_flower_bush", group: "scenes", source: include_str!("../../../../assets/scenes/scene_flower_bush.yaml") },
    EmbeddedBlueprint { id: "scene_guild_banner", group: "scenes", source: include_str!("../../../../assets/scenes/scene_guild_banner.yaml") },
    EmbeddedBlueprint { id: "scene_guild_statue", group: "scenes", source: include_str!("../../../../assets/scenes/scene_guild_statue.yaml") },
    EmbeddedBlueprint { id: "scene_huoshan_lava_altar", group: "scenes", source: include_str!("../../../../assets/scenes/scene_huoshan_lava_altar.yaml") },
    EmbeddedBlueprint { id: "scene_ice_arch", group: "scenes", source: include_str!("../../../../assets/scenes/scene_ice_arch.yaml") },
    EmbeddedBlueprint { id: "scene_incense_burner", group: "scenes", source: include_str!("../../../../assets/scenes/scene_incense_burner.yaml") },
    EmbeddedBlueprint { id: "scene_inn_house", group: "scenes", source: include_str!("../../../../assets/scenes/scene_inn_house.yaml") },
    EmbeddedBlueprint { id: "scene_jade_railing", group: "scenes", source: include_str!("../../../../assets/scenes/scene_jade_railing.yaml") },
    EmbeddedBlueprint { id: "scene_jianzhong_stele", group: "scenes", source: include_str!("../../../../assets/scenes/scene_jianzhong_stele.yaml") },
    EmbeddedBlueprint { id: "scene_kunlun_ice_altar", group: "scenes", source: include_str!("../../../../assets/scenes/scene_kunlun_ice_altar.yaml") },
    EmbeddedBlueprint { id: "scene_lantern_post", group: "scenes", source: include_str!("../../../../assets/scenes/scene_lantern_post.yaml") },
    EmbeddedBlueprint { id: "scene_leize_thunder_pillar", group: "scenes", source: include_str!("../../../../assets/scenes/scene_leize_thunder_pillar.yaml") },
    EmbeddedBlueprint { id: "scene_longgong_coral", group: "scenes", source: include_str!("../../../../assets/scenes/scene_longgong_coral.yaml") },
    EmbeddedBlueprint { id: "scene_lotus_pond", group: "scenes", source: include_str!("../../../../assets/scenes/scene_lotus_pond.yaml") },
    EmbeddedBlueprint { id: "scene_market_stall", group: "scenes", source: include_str!("../../../../assets/scenes/scene_market_stall.yaml") },
    EmbeddedBlueprint { id: "scene_mozhu_bamboo", group: "scenes", source: include_str!("../../../../assets/scenes/scene_mozhu_bamboo.yaml") },
    EmbeddedBlueprint { id: "scene_palace_hall", group: "scenes", source: include_str!("../../../../assets/scenes/scene_palace_hall.yaml") },
    EmbeddedBlueprint { id: "scene_peach_tree", group: "scenes", source: include_str!("../../../../assets/scenes/scene_peach_tree.yaml") },
    EmbeddedBlueprint { id: "scene_pine_ancient", group: "scenes", source: include_str!("../../../../assets/scenes/scene_pine_ancient.yaml") },
    EmbeddedBlueprint { id: "scene_portal", group: "scenes", source: include_str!("../../../../assets/scenes/scene_portal.yaml") },
    EmbeddedBlueprint { id: "scene_rock_mountain", group: "scenes", source: include_str!("../../../../assets/scenes/scene_rock_mountain.yaml") },
    EmbeddedBlueprint { id: "scene_stone_bridge", group: "scenes", source: include_str!("../../../../assets/scenes/scene_stone_bridge.yaml") },
    EmbeddedBlueprint { id: "scene_stone_stairs", group: "scenes", source: include_str!("../../../../assets/scenes/scene_stone_stairs.yaml") },
    EmbeddedBlueprint { id: "scene_stone_torii", group: "scenes", source: include_str!("../../../../assets/scenes/scene_stone_torii.yaml") },
    EmbeddedBlueprint { id: "scene_sword_rack", group: "scenes", source: include_str!("../../../../assets/scenes/scene_sword_rack.yaml") },
    EmbeddedBlueprint { id: "scene_tile_flagstone", group: "scenes", source: include_str!("../../../../assets/scenes/scene_tile_flagstone.yaml") },
    EmbeddedBlueprint { id: "scene_tile_grass_jade", group: "scenes", source: include_str!("../../../../assets/scenes/scene_tile_grass_jade.yaml") },
    EmbeddedBlueprint { id: "scene_tile_kunlun_frost", group: "scenes", source: include_str!("../../../../assets/scenes/scene_tile_kunlun_frost.yaml") },
    EmbeddedBlueprint { id: "scene_tile_longgong_sea", group: "scenes", source: include_str!("../../../../assets/scenes/scene_tile_longgong_sea.yaml") },
    EmbeddedBlueprint { id: "scene_tile_volcanic_obsidian", group: "scenes", source: include_str!("../../../../assets/scenes/scene_tile_volcanic_obsidian.yaml") },
    EmbeddedBlueprint { id: "scene_volcanic_vent", group: "scenes", source: include_str!("../../../../assets/scenes/scene_volcanic_vent.yaml") },
    EmbeddedBlueprint { id: "scene_waterfall_cliff", group: "scenes", source: include_str!("../../../../assets/scenes/scene_waterfall_cliff.yaml") },
    EmbeddedBlueprint { id: "scene_waystone", group: "scenes", source: include_str!("../../../../assets/scenes/scene_waystone.yaml") },
    EmbeddedBlueprint { id: "scene_willow_tree", group: "scenes", source: include_str!("../../../../assets/scenes/scene_willow_tree.yaml") },
    EmbeddedBlueprint { id: "scene_wood_bridge", group: "scenes", source: include_str!("../../../../assets/scenes/scene_wood_bridge.yaml") },
    EmbeddedBlueprint { id: "scene_yaowang_furnace", group: "scenes", source: include_str!("../../../../assets/scenes/scene_yaowang_furnace.yaml") },
    EmbeddedBlueprint { id: "scene_youming_rift_altar", group: "scenes", source: include_str!("../../../../assets/scenes/scene_youming_rift_altar.yaml") },
    // --- 专项 7 新增 30 项专属门派/坊市/五岳/太虚/帮战/星宿地标 ---
    EmbeddedBlueprint { id: "scene_arena_banner_set", group: "scenes", source: include_str!("../../../../assets/scenes/scene_arena_banner_set.yaml") },
    EmbeddedBlueprint { id: "scene_azure_dragon_statue", group: "scenes", source: include_str!("../../../../assets/scenes/scene_azure_dragon_statue.yaml") },
    EmbeddedBlueprint { id: "scene_bazaar_dome", group: "scenes", source: include_str!("../../../../assets/scenes/scene_bazaar_dome.yaml") },
    EmbeddedBlueprint { id: "scene_bazaar_podium", group: "scenes", source: include_str!("../../../../assets/scenes/scene_bazaar_podium.yaml") },
    EmbeddedBlueprint { id: "scene_bronze_mech_door", group: "scenes", source: include_str!("../../../../assets/scenes/scene_bronze_mech_door.yaml") },
    EmbeddedBlueprint { id: "scene_celestial_gate", group: "scenes", source: include_str!("../../../../assets/scenes/scene_celestial_gate.yaml") },
    EmbeddedBlueprint { id: "scene_citadel_gatehouse", group: "scenes", source: include_str!("../../../../assets/scenes/scene_citadel_gatehouse.yaml") },
    EmbeddedBlueprint { id: "scene_dragon_pillar", group: "scenes", source: include_str!("../../../../assets/scenes/scene_dragon_pillar.yaml") },
    EmbeddedBlueprint { id: "scene_frostfire_pillar", group: "scenes", source: include_str!("../../../../assets/scenes/scene_frostfire_pillar.yaml") },
    EmbeddedBlueprint { id: "scene_guild_beast_altar", group: "scenes", source: include_str!("../../../../assets/scenes/scene_guild_beast_altar.yaml") },
    EmbeddedBlueprint { id: "scene_guild_hall", group: "scenes", source: include_str!("../../../../assets/scenes/scene_guild_hall.yaml") },
    EmbeddedBlueprint { id: "scene_hexagram_wheel", group: "scenes", source: include_str!("../../../../assets/scenes/scene_hexagram_wheel.yaml") },
    EmbeddedBlueprint { id: "scene_ice_chain_pillar", group: "scenes", source: include_str!("../../../../assets/scenes/scene_ice_chain_pillar.yaml") },
    EmbeddedBlueprint { id: "scene_jishi_herb_rack", group: "scenes", source: include_str!("../../../../assets/scenes/scene_jishi_herb_rack.yaml") },
    EmbeddedBlueprint { id: "scene_jishi_pavilion", group: "scenes", source: include_str!("../../../../assets/scenes/scene_jishi_pavilion.yaml") },
    EmbeddedBlueprint { id: "scene_leyline_crystal_flag", group: "scenes", source: include_str!("../../../../assets/scenes/scene_leyline_crystal_flag.yaml") },
    EmbeddedBlueprint { id: "scene_lingxu_armillary", group: "scenes", source: include_str!("../../../../assets/scenes/scene_lingxu_armillary.yaml") },
    EmbeddedBlueprint { id: "scene_lingxu_pagoda", group: "scenes", source: include_str!("../../../../assets/scenes/scene_lingxu_pagoda.yaml") },
    EmbeddedBlueprint { id: "scene_starlight_bridge", group: "scenes", source: include_str!("../../../../assets/scenes/scene_starlight_bridge.yaml") },
    EmbeddedBlueprint { id: "scene_taixu_merchant_tent", group: "scenes", source: include_str!("../../../../assets/scenes/scene_taixu_merchant_tent.yaml") },
    EmbeddedBlueprint { id: "scene_tianjian_forge", group: "scenes", source: include_str!("../../../../assets/scenes/scene_tianjian_forge.yaml") },
    EmbeddedBlueprint { id: "scene_tianjian_monolith", group: "scenes", source: include_str!("../../../../assets/scenes/scene_tianjian_monolith.yaml") },
    EmbeddedBlueprint { id: "scene_treasure_case", group: "scenes", source: include_str!("../../../../assets/scenes/scene_treasure_case.yaml") },
    EmbeddedBlueprint { id: "scene_vermilion_brazier", group: "scenes", source: include_str!("../../../../assets/scenes/scene_vermilion_brazier.yaml") },
    EmbeddedBlueprint { id: "scene_vermilion_phoenix_statue", group: "scenes", source: include_str!("../../../../assets/scenes/scene_vermilion_phoenix_statue.yaml") },
    EmbeddedBlueprint { id: "scene_war_drum_stage", group: "scenes", source: include_str!("../../../../assets/scenes/scene_war_drum_stage.yaml") },
    EmbeddedBlueprint { id: "scene_wuxing_obelisk", group: "scenes", source: include_str!("../../../../assets/scenes/scene_wuxing_obelisk.yaml") },
    EmbeddedBlueprint { id: "scene_xuanlei_conduit", group: "scenes", source: include_str!("../../../../assets/scenes/scene_xuanlei_conduit.yaml") },
    EmbeddedBlueprint { id: "scene_xuanlei_tower", group: "scenes", source: include_str!("../../../../assets/scenes/scene_xuanlei_tower.yaml") },
    EmbeddedBlueprint { id: "scene_yinyang_stele", group: "scenes", source: include_str!("../../../../assets/scenes/scene_yinyang_stele.yaml") },

    // --- 34 Battle Skill, Passive & Buff VFX (26 unique class skills + 4 passives + 4 buffs) ---
    EmbeddedBlueprint { id: "vfx_buff_antiheal", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_buff_antiheal.yaml") },
    EmbeddedBlueprint { id: "vfx_buff_atk_def", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_buff_atk_def.yaml") },
    EmbeddedBlueprint { id: "vfx_buff_burn", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_buff_burn.yaml") },
    EmbeddedBlueprint { id: "vfx_buff_shield", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_buff_shield.yaml") },
    EmbeddedBlueprint { id: "vfx_fire_lotus", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_fire_lotus.yaml") },
    EmbeddedBlueprint { id: "vfx_heal_aura", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_heal_aura.yaml") },
    EmbeddedBlueprint { id: "vfx_ice_freeze", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_ice_freeze.yaml") },
    EmbeddedBlueprint { id: "vfx_jishi_lotus_cleanse", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_jishi_lotus_cleanse.yaml") },
    EmbeddedBlueprint { id: "vfx_jishi_lotus_wrath", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_jishi_lotus_wrath.yaml") },
    EmbeddedBlueprint { id: "vfx_jishi_panshi", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_jishi_panshi.yaml") },
    EmbeddedBlueprint { id: "vfx_jishi_phys_ward", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_jishi_phys_ward.yaml") },
    EmbeddedBlueprint { id: "vfx_jishi_qiming", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_jishi_qiming.yaml") },
    EmbeddedBlueprint { id: "vfx_jishi_shield_heal", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_jishi_shield_heal.yaml") },
    EmbeddedBlueprint { id: "vfx_lightning_strike", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_lightning_strike.yaml") },
    EmbeddedBlueprint { id: "vfx_lingxu_chengxin", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_lingxu_chengxin.yaml") },
    EmbeddedBlueprint { id: "vfx_lingxu_shigu", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_lingxu_shigu.yaml") },
    EmbeddedBlueprint { id: "vfx_lingxu_taiyi", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_lingxu_taiyi.yaml") },
    EmbeddedBlueprint { id: "vfx_passive_jishi", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_passive_jishi.yaml") },
    EmbeddedBlueprint { id: "vfx_passive_lingxu", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_passive_lingxu.yaml") },
    EmbeddedBlueprint { id: "vfx_passive_tianjian", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_passive_tianjian.yaml") },
    EmbeddedBlueprint { id: "vfx_passive_xuanlei", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_passive_xuanlei.yaml") },
    EmbeddedBlueprint { id: "vfx_revive_lotus", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_revive_lotus.yaml") },
    EmbeddedBlueprint { id: "vfx_seal_talisman", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_seal_talisman.yaml") },
    EmbeddedBlueprint { id: "vfx_soul_maze", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_soul_maze.yaml") },
    EmbeddedBlueprint { id: "vfx_sword_rain", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_sword_rain.yaml") },
    EmbeddedBlueprint { id: "vfx_tianjian_antiheal", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_tianjian_antiheal.yaml") },
    EmbeddedBlueprint { id: "vfx_tianjian_cangfeng", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_tianjian_cangfeng.yaml") },
    EmbeddedBlueprint { id: "vfx_tianjian_counter", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_tianjian_counter.yaml") },
    EmbeddedBlueprint { id: "vfx_tianjian_pierce_star", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_tianjian_pierce_star.yaml") },
    EmbeddedBlueprint { id: "vfx_triple_slash", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_triple_slash.yaml") },
    EmbeddedBlueprint { id: "vfx_xuanlei_karma_flame", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_xuanlei_karma_flame.yaml") },
    EmbeddedBlueprint { id: "vfx_xuanlei_mana_drain", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_xuanlei_mana_drain.yaml") },
    EmbeddedBlueprint { id: "vfx_xuanlei_shield_break", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_xuanlei_shield_break.yaml") },
    EmbeddedBlueprint { id: "vfx_xuanlei_spirit_focus", group: "vfx", source: include_str!("../../../../assets/vfx/vfx_xuanlei_spirit_focus.yaml") },
];

pub const MAP_BLUEPRINTS: &[EmbeddedBlueprint] = &[
    // 5 Safe Zones
    EmbeddedBlueprint { id: "map_changan_city", group: "maps", source: include_str!("../../../../assets/maps/map_changan_city.json") },
    EmbeddedBlueprint { id: "map_qingqiu_taolin", group: "maps", source: include_str!("../../../../assets/maps/map_qingqiu_taolin.json") },
    EmbeddedBlueprint { id: "map_baicao_valley", group: "maps", source: include_str!("../../../../assets/maps/map_baicao_valley.json") },
    EmbeddedBlueprint { id: "map_mozhu_manor", group: "maps", source: include_str!("../../../../assets/maps/map_mozhu_manor.json") },
    EmbeddedBlueprint { id: "map_canglan_palace", group: "maps", source: include_str!("../../../../assets/maps/map_canglan_palace.json") },
    // 5 Conquerable Open-PVP Zones (50%)
    EmbeddedBlueprint { id: "map_jianzhong_pvp", group: "maps", source: include_str!("../../../../assets/maps/map_jianzhong_pvp.json") },
    EmbeddedBlueprint { id: "map_leize_pvp", group: "maps", source: include_str!("../../../../assets/maps/map_leize_pvp.json") },
    EmbeddedBlueprint { id: "map_kunlun_pvp", group: "maps", source: include_str!("../../../../assets/maps/map_kunlun_pvp.json") },
    EmbeddedBlueprint { id: "map_huoshan_pvp", group: "maps", source: include_str!("../../../../assets/maps/map_huoshan_pvp.json") },
    EmbeddedBlueprint { id: "map_youming_pvp", group: "maps", source: include_str!("../../../../assets/maps/map_youming_pvp.json") },
];

pub use super::audio_blueprints::AUDIO_BLUEPRINTS;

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
    pub items_catalog_verified: usize,
    pub distinct_item_blueprints: usize,
}

/// Default maximum number of Tier-2 on-demand streamed maps retained in memory LRU cache
/// (core embedded maps remain pinned and are never evicted).
pub const DEFAULT_MAX_STREAMED_MAPS: usize = 12;

/// Pure-memory catalog of all declarative visual, map, and audio blueprints,
/// supporting both Tier-1 core embedded maps and Tier-2 on-demand streamed maps with LRU eviction.
#[derive(Debug, Clone)]
pub struct AssetCatalog {
    pub(super) visuals: BTreeMap<String, Value>,
    pub(super) maps: BTreeMap<String, String>,
    pinned_maps: BTreeSet<String>,
    streamed_lru: VecDeque<String>,
    max_streamed_maps: usize,
    pub(super) audios: BTreeMap<String, Value>,
    ui_blueprints: BTreeMap<String, String>,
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
        let mut pinned_maps = BTreeSet::new();
        for (id, src) in map_sources {
            let _ = parse_json(src)
                .map_err(|e| format!("Failed parsing map blueprint '{id}': {e}"))?;
            maps.insert(id.clone(), src.clone());
            pinned_maps.insert(id.clone());
        }
        let mut audios = BTreeMap::new();
        for (id, src) in audio_sources {
            let val = parse_yaml(src)
                .map_err(|e| format!("Failed parsing audio blueprint '{id}': {e}"))?;
            audios.insert(id.clone(), val);
        }
        let mut ui_blueprints = BTreeMap::new();
        for entry in super::ui_blueprints::UI_BLUEPRINTS {
            ui_blueprints.insert(entry.id.to_string(), entry.source.to_string());
        }
        Ok(Self {
            visuals,
            maps,
            pinned_maps,
            streamed_lru: VecDeque::new(),
            max_streamed_maps: DEFAULT_MAX_STREAMED_MAPS,
            audios,
            ui_blueprints,
        })
    }

    /// Construct an `AssetCatalog` from raw maps including declarative `assets/ui/*.yaml` overrides.
    pub fn from_raw_maps_with_ui(
        visual_sources: &BTreeMap<String, String>,
        map_sources: &BTreeMap<String, String>,
        audio_sources: &BTreeMap<String, String>,
        ui_sources: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let mut cat = Self::from_raw_maps(visual_sources, map_sources, audio_sources)?;
        for (id, src) in ui_sources {
            cat.ui_blueprints.insert(id.clone(), src.clone());
        }
        Ok(cat)
    }

    /// Parse and index all compile-time embedded pure-text blueprints (zero filesystem IO).
    pub fn load_embedded() -> Result<Self, String> {
        let mut visuals = BTreeMap::new();
        for entry in VISUAL_BLUEPRINTS
            .iter()
            .chain(super::item_blueprints::ITEM_BLUEPRINTS.iter())
            .chain(super::life_vfx_blueprints::LIFE_VFX_BLUEPRINTS.iter())
            .chain(super::pet_blueprints::EXPANDED_PET_BLUEPRINTS.iter())
        {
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
        let mut pinned_maps = BTreeSet::new();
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
            pinned_maps.insert(entry.id.to_string());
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

        let mut ui_blueprints = BTreeMap::new();
        for entry in super::ui_blueprints::UI_BLUEPRINTS {
            ui_blueprints.insert(entry.id.to_string(), entry.source.to_string());
        }

        Ok(Self {
            visuals,
            maps,
            pinned_maps,
            streamed_lru: VecDeque::new(),
            max_streamed_maps: DEFAULT_MAX_STREAMED_MAPS,
            audios,
            ui_blueprints,
        })
    }

    /// Parse strictly `AUDIO_BLUEPRINTS` (zero visual/map YAML overhead) for the dedicated Audio Worker.
    pub fn load_embedded_audio_only() -> Result<Self, String> {
        let mut audios = BTreeMap::new();
        for entry in AUDIO_BLUEPRINTS {
            let val = parse_yaml(entry.source)
                .map_err(|e| format!("Failed parsing audio blueprint '{}': {e}", entry.id))?;
            audios.insert(entry.id.to_string(), val);
        }
        Ok(Self {
            visuals: BTreeMap::new(),
            maps: BTreeMap::new(),
            pinned_maps: BTreeSet::new(),
            streamed_lru: VecDeque::new(),
            max_streamed_maps: DEFAULT_MAX_STREAMED_MAPS,
            audios,
            ui_blueprints: BTreeMap::new(),
        })
    }

    /// Total raw uncompressed UTF-8 byte footprint of all embedded blueprints.
    pub fn total_embedded_bytes() -> usize {
        VISUAL_BLUEPRINTS.iter().map(|b| b.source.len()).sum::<usize>()
            + super::item_blueprints::ITEM_BLUEPRINTS
                .iter()
                .map(|b| b.source.len())
                .sum::<usize>()
            + super::pet_blueprints::EXPANDED_PET_BLUEPRINTS
                .iter()
                .map(|b| b.source.len())
                .sum::<usize>()
            + super::life_vfx_blueprints::LIFE_VFX_BLUEPRINTS.iter().map(|b| b.source.len()).sum::<usize>()
            + MAP_BLUEPRINTS.iter().map(|b| b.source.len()).sum::<usize>()
            + AUDIO_BLUEPRINTS.iter().map(|b| b.source.len()).sum::<usize>()
    }

    pub fn total_visual_blueprints() -> usize {
        VISUAL_BLUEPRINTS.len()
            + super::item_blueprints::ITEM_BLUEPRINTS.len() + super::life_vfx_blueprints::LIFE_VFX_BLUEPRINTS.len()
            + super::pet_blueprints::EXPANDED_PET_BLUEPRINTS.len()
    }

    pub fn has_visual(&self, id: &str) -> bool {
        self.visuals.contains_key(id) || xianforge_core::find_builtin_appearance(id).is_some()
    }

    pub fn has_map(&self, id: &str) -> bool {
        self.maps.contains_key(id)
    }

    pub fn has_audio(&self, id: &str) -> bool {
        self.audios.contains_key(id)
    }

    /// Dev hot-reload hooks for single visual/UI YAML replacement without restarting.
    pub fn hot_replace_visual_yaml(&mut self, id: &str, yaml: &str) -> Result<(), String> {
        self.visuals.insert(id.to_string(), parse_yaml(yaml)?);
        Ok(())
    }
    pub fn hot_replace_ui_yaml(&mut self, id: &str, yaml: &str) -> Result<(), String> {
        let _ = parse_yaml(yaml)?;
        self.ui_blueprints.insert(id.to_string(), yaml.to_string());
        Ok(())
    }
    pub fn ui_blueprint_yaml(&self, id: &str) -> Option<&str> { self.ui_blueprints.get(id).map(String::as_str) }

    pub fn ui_blueprint_count(&self) -> usize {
        self.ui_blueprints.len()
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

    /// Compile a standalone 3D equipment icon model directly from any `appearance_id` (`app_*`),
    /// honoring exact five-tier sheen and `+10%` burn flame accents.
    pub fn compile_equipment_icon(
        &self,
        appearance_id: &str,
        grade: Grade,
        burn_active: bool,
    ) -> Result<AssetModel, String> {
        let tier = crate::paperdoll_cache::grade_to_paperdoll(grade);
        xianforge_core::build_equipment_icon_by_id(appearance_id, tier, burn_active)
            .ok_or_else(|| format!("Unknown equipment appearance_id '{appearance_id}'"))
    }

    /// Resolve `extends` / `dye_preset` and compile into a procedural 3D->2.5D `AssetModel`.
    pub fn compile_visual(&self, id: &str) -> Result<AssetModel, String> {
        if let Some(eq_model) = xianforge_core::build_equipment_icon_by_id(
            id,
            xianforge_core::PaperDollTier::Bing,
            false,
        ) {
            return Ok(eq_model);
        }
        let resolved = self.resolve_visual(id)?;
        compile_procedural_blueprint(&resolved)
    }

    /// Compile an item/medicine/equipment icon while honoring its five-tier grade (`戊..甲`).
    pub fn compile_visual_with_grade(&self, id: &str, grade: Grade) -> Result<AssetModel, String> {
        if let Ok(eq_model) = self.compile_equipment_icon(id, grade, false) {
            return Ok(eq_model);
        }
        let mut resolved = self.resolve_visual(id)?;
        let rarity_tag = match grade {
            Grade::Wu => "grade_wu",
            Grade::Ding => "grade_ding",
            Grade::Bing => "grade_bing",
            Grade::Yi => "grade_yi",
            Grade::Jia => "grade_jia",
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

    /// Register a Tier-2 on-demand streamed map JSON into memory (enforcing bounded LRU cache on
    /// non-pinned streamed maps so RAM stays tiny even across 34+ production maps).
    pub fn register_streamed_map(
        &mut self,
        map_grid_id: &str,
        json_source: &str,
    ) -> Result<MapData, String> {
        let val = parse_json(json_source)
            .map_err(|e| format!("Invalid streamed map JSON '{map_grid_id}': {e}"))?;
        let parsed = MapData::from_value(&val)?;
        if !parsed.id.is_empty() && parsed.id != map_grid_id {
            return Err(format!(
                "Streamed map id mismatch: expected '{map_grid_id}', got '{}'",
                parsed.id
            ));
        }
        self.maps
            .insert(map_grid_id.to_string(), json_source.to_string());

        if !self.pinned_maps.contains(map_grid_id) {
            if let Some(pos) = self.streamed_lru.iter().position(|id| id == map_grid_id) {
                self.streamed_lru.remove(pos);
            }
            self.streamed_lru.push_back(map_grid_id.to_string());
            let cap = self.max_streamed_maps.max(1);
            while self.streamed_lru.len() > cap {
                if let Some(evicted) = self.streamed_lru.pop_front() {
                    if !self.pinned_maps.contains(&evicted) {
                        self.maps.remove(&evicted);
                    }
                }
            }
        }
        Ok(parsed)
    }

    /// Number of currently resident non-pinned Tier-2 streamed maps in the LRU cache.
    pub fn streamed_map_count(&self) -> usize {
        self.streamed_lru.len()
    }

    /// Adjust the maximum number of resident Tier-2 streamed maps (pinned core maps unaffected).
    pub fn set_max_streamed_maps(&mut self, max_count: usize) {
        self.max_streamed_maps = max_count.max(1);
        while self.streamed_lru.len() > self.max_streamed_maps {
            if let Some(evicted) = self.streamed_lru.pop_front() {
                if !self.pinned_maps.contains(&evicted) {
                    self.maps.remove(&evicted);
                }
            }
        }
    }

    /// Native desktop / test helper: load a map from memory if resident, or transparently stream it
    /// from `<ext_dir>/<map_grid_id>.json` on disk and cache it in the Tier-2 LRU pool.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_map_or_disk(
        &mut self,
        map_grid_id: &str,
        ext_dir: &Path,
    ) -> Result<MapData, String> {
        if self.maps.contains_key(map_grid_id) {
            return self.load_map(map_grid_id);
        }
        let disk_path = ext_dir.join(format!("{map_grid_id}.json"));
        let raw = std::fs::read_to_string(&disk_path).map_err(|e| {
            format!(
                "Map '{map_grid_id}' not resident and failed reading {}: {e}",
                disk_path.display()
            )
        })?;
        self.register_streamed_map(map_grid_id, &raw)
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
}
