//! Integration verification for TODO #12:
//! - Automatic `__paperdoll__:` on-demand compilation & bounded LRU eviction (CPU + GPU)
//! - Real-time self & AOI peer dress-up / strip-to-plain sync in `WorldClientState`
//! - Real-time equipped appearance rendering in `BattleClientState`
//! - Live headless `wgpu` before/after pixel-diff proof (plain under-robe -> live 6-slot swap)

use std::path::PathBuf;

use game_client::world_scene::WorldClientState;
use game_client::{
    paperdoll_asset_key, AssetCatalog, BattleClientState, Camera25D, ProceduralMeshCache,
    SceneDrawRequest, WgpuRenderer, PAPERDOLL_ASSET_PREFIX,
};
use game_data::{ClassId, EquipSlot, FormationPos, GameData, Grade, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleSide, BattleSnapshot, BattleUnitSnapshot, CharSnapshot, CombatStats,
    EntitySummary, EquipSnapshot, EquippedAppearanceEntry, ServerMsg, UnitRef,
};
use xianforge_core::core::math3d::Vec3;

fn app_entry(slot: EquipSlot, id: &str, grade: Grade, burn: bool) -> EquippedAppearanceEntry {
    EquippedAppearanceEntry {
        slot,
        appearance_id: id.into(),
        grade,
        burn_active: burn,
    }
}

fn mock_char(
    char_id: u64,
    class_id: ClassId,
    hero_asset: &str,
    equips: Vec<EquipSnapshot>,
) -> CharSnapshot {
    CharSnapshot {
        char_id,
        name: "青云剑客".into(),
        class_id,
        sect_chosen: true,
        hero_asset_id: hero_asset.into(),
        appearance: Default::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 6,
        talents: Vec::new(),
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 8,
        silver: 10_000,
        guild_id: None,
        guild_name: None,
        equipment: equips,
        artifacts: Vec::new(),
        pets: Vec::new(),
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 2,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 0,
        pet_skill_books: Vec::new(),
        inventory: Default::default(),
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    }
}

fn mock_equip(
    id: u64,
    slot: EquipSlot,
    app_id: &str,
    grade: Grade,
    equipped: bool,
    burn: bool,
) -> EquipSnapshot {
    EquipSnapshot {
        item_id: id,
        item_def_id: String::new(),
        slot,
        grade,
        name: app_id.into(),
        appearance_id: app_id.into(),
        identified: true,
        primary_value: 100,
        secondary_value: 200,
        affixes: Vec::new(),
        gem_kind: None,
        gem_level: 0,
        potential_active: false,
        activated_war_epoch: None,
        extension_charges: 0,
        burn_active: burn,
        burn_war_epoch: if burn { Some(1) } else { None },
        burn_renewal_charges: 0,
        burn_withered_epoch: None,
        enlightenment: None,
        tradable: grade.is_tradable(),
        equipped,
        container: if equipped {
            shared_proto::ItemContainer::Equipped
        } else {
            shared_proto::ItemContainer::Bag
        },
        crafter_name: None,
        crafter_badge: None,
        guaranteed_min_grade: None,
    }
}

#[test]
fn paperdoll_lru_cache_evicts_least_recently_used_and_tracks_gpu_evictions() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");
    let mut cache = ProceduralMeshCache::with_paperdoll_capacity(3);

    let k_qingyun = paperdoll_asset_key(
        "hero_jianxiake",
        &[app_entry(EquipSlot::Armor, "app_armor_qingyun_robe", Grade::Bing, false)],
    );
    let k_xuantie = paperdoll_asset_key(
        "hero_jianxiake",
        &[app_entry(EquipSlot::Armor, "app_armor_xuantie_plate", Grade::Yi, false)],
    );
    let k_zixiao = paperdoll_asset_key(
        "hero_jianxiake",
        &[app_entry(EquipSlot::Armor, "app_armor_zixiao_vestment", Grade::Jia, false)],
    );
    let k_chiyan = paperdoll_asset_key(
        "hero_jianxiake",
        &[app_entry(EquipSlot::Armor, "app_armor_chiyan_raiment", Grade::Jia, true)],
    );

    assert!(k_qingyun.starts_with(PAPERDOLL_ASSET_PREFIX));
    assert_eq!(paperdoll_asset_key("hero_jianxiake", &[]), "hero_jianxiake");

    let _ = cache.get_or_compile(&catalog, &k_qingyun).expect("compile qingyun");
    let _ = cache.get_or_compile(&catalog, &k_xuantie).expect("compile xuantie");
    let _ = cache.get_or_compile(&catalog, &k_zixiao).expect("compile zixiao");
    assert_eq!(cache.paperdoll_cache_len(), 3);
    assert_eq!(cache.paperdoll_evictions(), 0);

    // Touch qingyun so xuantie becomes the true least-recently-used entry!
    let hits_before = cache.cache_hits;
    let _ = cache.get_or_compile(&catalog, &k_qingyun).expect("hit qingyun");
    assert_eq!(cache.cache_hits, hits_before + 1);

    // Inserting 4th combination must evict xuantie (not qingyun!)
    let _ = cache.get_or_compile(&catalog, &k_chiyan).expect("compile chiyan");
    assert_eq!(cache.paperdoll_cache_len(), 3);
    assert_eq!(cache.paperdoll_evictions(), 1);
    let evicted = cache.drain_evicted_gpu_keys();
    assert_eq!(evicted, vec![k_xuantie]);
    assert!(cache.drain_evicted_gpu_keys().is_empty());
}

#[test]
fn world_aoi_and_battle_scenes_emit_live_paperdoll_draw_requests() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut world = WorldClientState::new(data.clone(), catalog.clone());

    // 1. Plain-robe spawn -> base hero asset_id for both self and AOI peer
    let self_plain = mock_char(1, ClassId::Tianjian, "hero_jianxiake", Vec::new());
    let peer_plain = EntitySummary {
        char_id: 2,
        name: "雪衣仙子".into(),
        class_id: ClassId::Jishi,
        sect_chosen: true,
        hero_asset_id: "hero_xuancaie".into(),
        appearance: Default::default(),
        guild_id: None,
        guild_name: None,
        is_map_owner_guild: false,
        pos_x: 12,
        pos_y: 8,
        has_potential_aura: false,
        in_battle: false,
        party_id: None,
        is_party_leader: false,
        party_follow_index: None,
        equipped_appearances: Vec::new(),
    };
    world.apply_server_msg(ServerMsg::CharSnapshot(Box::new(self_plain)));
    world.apply_server_msg(ServerMsg::MapEntered {
        map_id: "M01".into(),
        is_pvp: false,
        owner_guild_id: None,
        owner_guild_name: None,
        entities: vec![peer_plain.clone()],
    });

    let (_, draws_plain) = world.build_25d_scene_draws(0.1);
    assert!(draws_plain.iter().any(|d| d.asset_id == "hero_jianxiake"));
    assert!(draws_plain.iter().any(|d| d.asset_id == "hero_xuancaie"));
    assert!(!draws_plain.iter().any(|d| d.asset_id.starts_with(PAPERDOLL_ASSET_PREFIX)));

    // 2. Equip armor + weapon (with Burn!) on self AND update peer via AoiSync -> instant paperdoll swap!
    let self_dressed = mock_char(
        1,
        ClassId::Tianjian,
        "hero_jianxiake",
        vec![
            mock_equip(101, EquipSlot::Armor, "app_armor_chiyan_raiment", Grade::Jia, true, true),
            mock_equip(102, EquipSlot::Weapon, "app_weapon_chiyan_spear", Grade::Jia, true, true),
        ],
    );
    world.apply_server_msg(ServerMsg::CharSnapshot(Box::new(self_dressed)));
    let mut peer_dressed = peer_plain;
    peer_dressed.equipped_appearances = vec![
        app_entry(EquipSlot::Armor, "app_armor_bingxue_gown", Grade::Yi, false),
        app_entry(EquipSlot::Helmet, "app_helmet_bingxue_hairpin", Grade::Yi, false),
    ];
    world.apply_server_msg(ServerMsg::AoiSync {
        map_id: "M01".into(),
        entered: vec![peer_dressed],
        left: Vec::new(),
        moved: Vec::new(),
    });

    let (_, draws_dressed) = world.build_25d_scene_draws(0.2);
    assert!(draws_dressed.iter().any(|d| {
        d.asset_id.starts_with("__paperdoll__:hero_jianxiake|")
            && d.asset_id.contains("app_armor_chiyan_raiment:Jia:B")
    }));
    assert!(draws_dressed.iter().any(|d| {
        d.asset_id.starts_with("__paperdoll__:hero_xuancaie|")
            && d.asset_id.contains("app_armor_bingxue_gown:Yi")
    }));

    // 3. Unequipping all self gear reverts immediately to plain white under-robe ("hero_jianxiake")!
    let self_stripped = mock_char(1, ClassId::Tianjian, "hero_jianxiake", Vec::new());
    world.apply_server_msg(ServerMsg::CharSnapshot(Box::new(self_stripped)));
    let (_, draws_stripped) = world.build_25d_scene_draws(0.3);
    assert!(draws_stripped.iter().any(|d| d.asset_id == "hero_jianxiake"));

    // 4. Battle scene also renders equipped player appearances dynamically!
    let unit_ref = UnitRef {
        side: BattleSide::TeamA,
        slot: 0,
    };
    let mut battle = BattleClientState::new(data, catalog, unit_ref, ClassId::Tianjian);
    battle.snapshot = Some(BattleSnapshot {
        battle_id: 99,
        context: BattleContext::PvpWild { map_id: "M02".into() },
        turn: 1,
        turn_deadline_secs: 30,
        seed: 7,
        units: vec![BattleUnitSnapshot {
            unit_ref,
            name: "青云剑客".into(),
            is_pet: false,
            class_id: Some(ClassId::Tianjian),
            asset_id: "hero_jianxiake".into(),
            hp: 1000,
            max_hp: 1000,
            mp: 500,
            max_mp: 500,
            rage: 0,
            max_rage: 100,
            shield: 0,
            alive: true,
            summons_used: 0,
            medicines_used: 0,
            turn_medicines_taken: 0,
            statuses: Vec::new(),
            formation_pos: FormationPos::default(),
            party_effect: PartyEffectKind::default(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
            equipped_appearances: vec![
                app_entry(EquipSlot::Armor, "app_armor_zixiao_vestment", Grade::Jia, true),
                app_entry(EquipSlot::Weapon, "app_weapon_xuanlei_staff", Grade::Jia, true),
            ],
        encounter_summary: None,
    }],
    });
    let (_, battle_draws) = battle.build_25d_battle_draws(0.25);
    assert!(battle_draws.iter().any(|d| {
        d.asset_id.starts_with("__paperdoll__:hero_jianxiake|")
            && d.asset_id.contains("app_armor_zixiao_vestment:Jia:B")
    }));
}

#[test]
fn wgpu_renders_live_paperdoll_auto_compile_and_lru_gpu_purge() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::with_paperdoll_capacity(2);
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");

    let plain_key = paperdoll_asset_key("hero_jianxiake", &[]);
    let dressed_key = paperdoll_asset_key(
        "hero_jianxiake",
        &[
            app_entry(EquipSlot::Armor, "app_armor_chiyan_raiment", Grade::Jia, true),
            app_entry(EquipSlot::Helmet, "app_helmet_chiyan_headband", Grade::Jia, true),
            app_entry(EquipSlot::Belt, "app_belt_chiyan_waist", Grade::Jia, false),
            app_entry(EquipSlot::Boots, "app_boots_chiyan_stride", Grade::Jia, false),
            app_entry(EquipSlot::Necklace, "app_neck_chiyan_collar", Grade::Jia, false),
            app_entry(EquipSlot::Weapon, "app_weapon_chiyan_spear", Grade::Jia, true),
        ],
    );
    let peer_key = paperdoll_asset_key(
        "hero_xuancaie",
        &[
            app_entry(EquipSlot::Armor, "app_armor_bingxue_gown", Grade::Yi, false),
            app_entry(EquipSlot::Helmet, "app_helmet_bingxue_hairpin", Grade::Yi, false),
            app_entry(EquipSlot::Necklace, "app_neck_bingxue_shawl", Grade::Yi, false),
            app_entry(EquipSlot::Weapon, "app_weapon_jishi_gourd", Grade::Yi, false),
        ],
    );

    let cam = Camera25D {
        target: Vec3::new(0.0, 0.80, 0.0),
        half_height: 1.75,
        yaw_deg: 0.0,
        pitch_deg: 16.0, roll_deg: 0.0,
        distance: 18.0,
        outline_px: 1.15,
        vignette_strength: 0.0,
    };

    // Frame A: plain hero alone at origin
    let mut d_a = SceneDrawRequest::new(&plain_key, [0.0, 0.0, 0.2]);
    d_a.anim_name = Some("idle".into());
    d_a.yaw_deg = 16.0;
    let img_a = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 480, 360, &cam, 0.15, [0.08, 0.10, 0.16, 1.0], &[d_a])
        .expect("render plain frame");

    // Frame B: exact same entity swaps live to full Jia+Burn Chiyan set via automatic __paperdoll__: compile!
    let mut d_b = SceneDrawRequest::new(&dressed_key, [0.0, 0.0, 0.2]);
    d_b.anim_name = Some("idle".into());
    d_b.yaw_deg = 16.0;
    let img_b = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 480, 360, &cam, 0.15, [0.08, 0.10, 0.16, 1.0], &[d_b])
        .expect("render live swapped frame");

    let diff_px = img_a
        .rgba
        .as_chunks::<4>().0.iter()
        .zip(img_b.rgba.as_chunks::<4>().0.iter())
        .filter(|(a, b)| {
            (a[0] as i32 - b[0] as i32).abs()
                + (a[1] as i32 - b[1] as i32).abs()
                + (a[2] as i32 - b[2] as i32).abs()
                > 36
        })
        .count();
    assert!(
        diff_px > 2_500,
        "live paperdoll swap must dramatically change rendered hero pixels, got diff={diff_px}"
    );

    // Render trio: Plain Self -> Live Dressed Self (Jia+Burn) -> Dressed AOI Peer (Bingxue Yi)
    let mut s1 = SceneDrawRequest::new(&plain_key, [-1.85, 0.0, 0.2]);
    s1.anim_name = Some("idle".into());
    s1.yaw_deg = 16.0;
    let mut s2 = SceneDrawRequest::new(&dressed_key, [0.0, 0.0, 0.2]);
    s2.anim_name = Some("idle".into());
    s2.yaw_deg = 16.0;
    let mut s3 = SceneDrawRequest::new(&peer_key, [1.85, 0.0, 0.2]);
    s3.anim_name = Some("idle".into());
    s3.yaw_deg = -16.0;
    let img_side = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 960, 400, &cam, 0.15, [0.08, 0.10, 0.16, 1.0], &[s1, s2, s3])
        .expect("render trio");
    assert_eq!(mesh_cache.paperdoll_cache_len(), 2);

    // One more new paperdoll combination triggers LRU eviction & GPU purge cleanly!
    let extra_key = paperdoll_asset_key(
        "hero_longtaizi",
        &[app_entry(EquipSlot::Armor, "app_armor_xuantie_plate", Grade::Bing, false)],
    );
    let d_extra = SceneDrawRequest::new(&extra_key, [0.0, 0.0, 0.2]);
    let _ = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 240, &cam, 0.15, [0.08, 0.10, 0.16, 1.0], &[d_extra])
        .expect("render extra after LRU eviction");
    assert_eq!(mesh_cache.paperdoll_cache_len(), 2);
    assert_eq!(mesh_cache.paperdoll_evictions(), 1);

    if let Ok(out_path) = std::env::var("XIANEQUIP_TODO12_PPM") {
        let path = PathBuf::from(out_path);
        let mut ppm = format!("P6\n{} {}\n255\n", img_side.width, img_side.height).into_bytes();
        for px in img_side.rgba.as_chunks::<4>().0 {
            ppm.extend_from_slice(&px[..3]);
        }
        std::fs::write(&path, ppm).expect("save TODO #12 preview PPM");
    }
}
