use std::collections::BTreeMap;

use game_client::{
    AssetCatalog, BattleClientState, FloatingTextKind, PreAimTheme, ProceduralMeshCache,
    WgpuRenderer,
};
use game_data::{ClassId, GameData};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg,
    StatusEffectView, UnitRef,
};

#[test]
fn skill_button_views_reflect_live_6pt_talent_upgrades_and_disable_states() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };

    // 1. Tianjian with 万剑归霜 Lv.2 + 寒锋裂甲 Lv.2 + 绝锋破军 Lv.2
    let mut client = BattleClientState::new(data.clone(), catalog.clone(), self_ref, ClassId::Tianjian);
    client.talent_ranks.insert("tj_aoe_focus".into(), 2);
    client.talent_ranks.insert("tj_aoe_shred".into(), 2);
    client.talent_ranks.insert("tj_single_focus".into(), 2);

    let make_snap = |cid: ClassId, mp: u32, alive: bool, statuses: Vec<StatusEffectView>| BattleSnapshot {
        battle_id: 7701,
        context: BattleContext::PveActivity { activity_id: "star_mansions".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 1,
        units: vec![BattleUnitSnapshot {
            unit_ref: self_ref,
            name: "测剑".into(),
            class_id: Some(cid),
            is_pet: false,
            asset_id: "hero_jianxiake".into(),
            hp: if alive { 2000 } else { 0 },
            max_hp: 2000,
            mp,
            max_mp: 1000,
            rage: 100,
            max_rage: 150,
            shield: 0,
            alive,
            summons_used: 0,
            medicines_used: 0,
            turn_medicines_taken: 0,
            statuses,
            formation_pos: Default::default(),
            party_effect: Default::default(),
            equipped_appearances: Vec::new(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        }],
        encounter_summary: None,
    };

    client.apply_server_msg(ServerMsg::BattleStart(make_snap(ClassId::Tianjian, 500, true, vec![])));
    let btns = client.skill_buttons();
    let frost = btns.iter().find(|b| b.skill_id == "tianjian_frost_blades").expect("frost blades");
    assert_eq!(frost.base_max_targets, 4);
    assert_eq!(frost.max_targets, 5, "tj_aoe_focus Lv.2 must upgrade 千刃飞霜 4->5 targets");
    assert_eq!(frost.talent_bonuses.len(), 2, "must list both 万剑归霜 & 寒锋裂甲 bonuses");
    assert!(frost.rest_after_use);
    assert!(frost.enabled);

    let triple = btns.iter().find(|b| b.skill_id == "tianjian_triple_slash").expect("triple slash");
    assert_eq!(triple.hits, 3);
    assert_eq!(triple.ignore_def_pct, 8, "tj_single_focus Lv.2 adds +8% ignore def");

    // 2. Verify resting / sealed / no_mp / dead disable states emit exact disabled_kind
    client.apply_server_msg(ServerMsg::BattleStart(make_snap(
        ClassId::Tianjian,
        500,
        true,
        vec![StatusEffectView { key: "rest".into(), remaining_turns: 1, value: 0 }],
    )));
    assert_eq!(client.skill_buttons()[0].disabled_kind.as_deref(), Some("resting"));

    client.apply_server_msg(ServerMsg::BattleStart(make_snap(
        ClassId::Tianjian,
        500,
        true,
        vec![StatusEffectView { key: "seal_magic".into(), remaining_turns: 2, value: 0 }],
    )));
    assert_eq!(client.skill_buttons()[0].disabled_kind.as_deref(), Some("sealed"));

    client.apply_server_msg(ServerMsg::BattleStart(make_snap(ClassId::Tianjian, 20, true, vec![])));
    assert_eq!(client.skill_buttons()[0].disabled_kind.as_deref(), Some("no_mp"));

    // Downed revivable hero (StayCorpse) MUST remain able to pre-select spells in case revived!
    client.apply_server_msg(ServerMsg::BattleStart(make_snap(ClassId::Tianjian, 500, false, vec![])));
    assert!(client.skill_buttons()[0].enabled, "downed StayCorpse hero must be able to select spells");
    assert_eq!(client.skill_buttons()[0].disabled_kind, None);
    // Non-revivable ExitOnDeath unit still reports disabled_kind == Some("dead")
    let mut exit_snap = make_snap(ClassId::Tianjian, 500, false, vec![]);
    exit_snap.units[0].death_policy = shared_proto::DeathExitPolicy::ExitOnDeath;
    client.apply_server_msg(ServerMsg::BattleStart(exit_snap));
    assert_eq!(client.skill_buttons()[0].disabled_kind.as_deref(), Some("dead"));

    // 3. Jishi unlocked talent skills & target upgrades
    let mut jishi = BattleClientState::new(data, catalog, self_ref, ClassId::Jishi);
    jishi.unlocked_skills.push("jishi_phys_ward".into());
    jishi.talent_ranks.insert("js_group_heal".into(), 2);
    jishi.talent_ranks.insert("js_phys_immune_ward".into(), 2);
    jishi.apply_server_msg(ServerMsg::BattleStart(make_snap(ClassId::Jishi, 600, true, vec![])));
    let jbtns = jishi.skill_buttons();
    let rain = jbtns.iter().find(|b| b.skill_id == "jishi_spring_rain").expect("spring rain");
    assert_eq!(rain.max_targets, 5, "js_group_heal Lv.2 upgrades 春风化雨 4->5 targets");
    let ward = jbtns.iter().find(|b| b.skill_id == "jishi_phys_ward").expect("phys ward");
    assert!(ward.is_talent_unlocked);
    assert_eq!(ward.max_targets, 2, "js_phys_immune_ward Lv.2 protects 2 allies");
}

#[test]
fn pre_aim_3d_rings_and_arc_cutin_banners_and_parabolic_combat_floats_work_end_to_end() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");

    let self_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
    let dead_ally = UnitRef { side: BattleSide::TeamA, slot: 1 };
    let mut units = vec![
        BattleUnitSnapshot {
            unit_ref: self_ref, name: "天剑主".into(), class_id: Some(ClassId::Tianjian),
            is_pet: false, asset_id: "hero_jianxiake".into(),
            hp: 2000, max_hp: 2000, mp: 1000, max_mp: 1000, rage: 120, max_rage: 150,
            shield: 0, alive: true, summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
            statuses: vec![],
            formation_pos: Default::default(),
            party_effect: Default::default(),
            equipped_appearances: Vec::new(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        },
        BattleUnitSnapshot {
            unit_ref: dead_ally, name: "倒地队友".into(), class_id: Some(ClassId::Jishi),
            is_pet: false, asset_id: "hero_xuancaie".into(),
            hp: 0, max_hp: 2000, mp: 600, max_mp: 1000, rage: 20, max_rage: 150,
            shield: 0, alive: false, summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
            statuses: vec![],
            formation_pos: Default::default(),
            party_effect: Default::default(),
            equipped_appearances: Vec::new(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        },
    ];
    for slot in 0..5u8 {
        units.push(BattleUnitSnapshot {
            unit_ref: UnitRef { side: BattleSide::TeamB, slot },
            name: format!("敌将{slot}"), class_id: Some(ClassId::Xuanlei),
            is_pet: false, asset_id: "hero_longtaizi".into(),
            hp: 1800, max_hp: 1800, mp: 800, max_mp: 1000, rage: 50, max_rage: 150,
            shield: if slot == 0 { 150 } else { 0 }, alive: true,
            summons_used: 0, medicines_used: 0, turn_medicines_taken: 0,
            statuses: vec![],
            formation_pos: Default::default(),
            party_effect: Default::default(),
            equipped_appearances: Vec::new(),
            appearance: None,
            pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
        });
    }
    let snap = BattleSnapshot {
        battle_id: 8801,
        context: BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 42,
        units,
        encounter_summary: None,
    };

    let mut client = BattleClientState::new(data, catalog.clone(), self_ref, ClassId::Tianjian);
    client.talent_ranks.insert("tj_aoe_focus".into(), 2); // upgrades 千刃飞霜 4 -> 5 targets!
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));

    // 1. Baseline 3D draws without hovered skill
    let (cam0, base_draws) = client.build_25d_battle_draws(0.25);
    let base_frame = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 200, &cam0, 0.25, [0.05, 0.07, 0.13, 1.0], &base_draws)
        .expect("render baseline arena");

    // 2. Hover 千刃飞霜 (upgraded to 5 targets): 1 primary + 4 secondaries + 7 aiming beads + 1 caster ring = +13 draws!
    client.set_hovered_skill(Some("tianjian_frost_blades".into()));
    let preview = client.resolve_pre_aim_preview().expect("resolve pre-aim preview");
    assert_eq!(preview.theme, PreAimTheme::AttackRed);
    assert_eq!(preview.max_targets, 5);
    assert!(preview.primary_target.is_some());
    assert_eq!(preview.secondary_targets.len(), 4, "must highlight all 4 secondary AOE targets");

    let (cam1, aim_draws) = client.build_25d_battle_draws(0.25);
    assert_eq!(
        aim_draws.len(),
        base_draws.len() + 13,
        "1 caster ring + 1 primary ring + 7 arc beads + 4 secondary AOE rings"
    );
    let aim_frame = renderer
        .render_scene_offscreen(&catalog, &mut mesh_cache, 320, 200, &cam1, 0.25, [0.05, 0.07, 0.13, 1.0], &aim_draws)
        .expect("render 3D pre-aim arena");
    let diff_px = base_frame
        .rgba
        .as_chunks::<4>().0.iter()
        .zip(aim_frame.rgba.as_chunks::<4>().0.iter())
        .filter(|(a, b)| {
            (a[0] as i32 - b[0] as i32).abs()
                + (a[1] as i32 - b[1] as i32).abs()
                + (a[2] as i32 - b[2] as i32).abs()
                > 18
        })
        .count();
    assert!(diff_px > 250, "3D pre-aim rings & trajectory arc must visibly render, diff={diff_px}");

    // 3. Check Seal & Revive themes (Revive adds golden holy beam on dead ally!)
    client.set_hovered_skill(Some("lingxu_fengshen_seal".into()));
    assert_eq!(client.resolve_pre_aim_preview().unwrap().theme, PreAimTheme::SealPurpleGold);
    client.set_hovered_skill(Some("jishi_revive_dew".into()));
    let rev_prev = client.resolve_pre_aim_preview().unwrap();
    assert_eq!(rev_prev.theme, PreAimTheme::ReviveGold);
    assert_eq!(rev_prev.primary_target, Some(dead_ally));

    // 4. Cut-in banner + Parabolic multi-hit floats + ShieldBreak badge
    let enemy0 = UnitRef { side: BattleSide::TeamB, slot: 0 };
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 8801,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast {
                actor: self_ref,
                skill_id: "tianjian_triple_slash".into(),
                mp_spent: 120,
            },
            BattleEvent::DamageDealt {
                actor: self_ref,
                target: enemy0,
                amount: 340,
                shield_absorbed: 150,
                is_crit: false,
                is_magic_combo: false,
                protected_by: None,
            },
            BattleEvent::DamageDealt {
                actor: self_ref,
                target: enemy0,
                amount: 620,
                shield_absorbed: 0,
                is_crit: true,
                is_magic_combo: false,
                protected_by: None,
            },
        ],
        snapshot: snap,
    });
    assert!(client.hovered_skill_id.is_none(), "TurnResolution must auto-clear pre-aim hover");
    client.tick(0.02);
    let cutin = client.active_cutin.as_ref().expect("signature skill must trigger Cut-in");
    assert_eq!(cutin.title, "剑气三叠");
    assert_eq!(cutin.school, "tianjian");
    assert!(cutin.is_major);

    // Advance through both hits & verify ShieldBreak + combo_index=2 + parabolic velocity decay
    let mut saw_break = false;
    let mut saw_combo_crit = false;
    let mut first_crit_vy = None;
    let mut later_crit_vy = None;
    for _ in 0..75 {
        client.tick(0.03);
        for ft in &client.floating_texts {
            if ft.kind == FloatingTextKind::ShieldBreak {
                saw_break = true;
            }
            if ft.kind == FloatingTextKind::CritDamage && ft.combo_index >= 2 {
                saw_combo_crit = true;
                if first_crit_vy.is_none() {
                    first_crit_vy = Some(ft.velocity[1]);
                } else {
                    later_crit_vy = Some(ft.velocity[1]);
                }
            }
        }
    }
    assert!(saw_break, "Breaking shield must emit dedicated ShieldBreak floating text");
    assert!(saw_combo_crit, "Second hit must carry combo_index >= 2 on CritDamage");
    assert!(
        later_crit_vy.unwrap_or(99.0) < first_crit_vy.unwrap_or(-99.0),
        "Parabolic physics must decelerate upward velocity under gravity"
    );
    assert!(client.active_cutin.is_none(), "Cut-in must auto-dissolve cleanly after ~0.48s");
}

#[test]
fn skill_dojo_preview_casts_with_talent_upgrades_cutin_and_renders_on_wgpu() {
    let data = GameData::load_embedded().expect("game data");
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    let mut mesh_cache = ProceduralMeshCache::new();
    let mut renderer = WgpuRenderer::new_headless().expect("headless wgpu");

    // 1. Test Tianjian 千刃飞霜 with 万剑归霜 Lv.2 -> 5 targets + Cut-in + 3D wgpu render!
    let mut talents = BTreeMap::new();
    talents.insert("tj_aoe_focus".to_string(), 2u8);
    let (mut dojo, eff_targets, eff_power, _, bonuses) = BattleClientState::build_skill_dojo_preview(
        data.clone(),
        catalog.clone(),
        ClassId::Tianjian,
        "tianjian_frost_blades",
        talents,
    )
    .expect("build skill dojo preview");
    assert_eq!(eff_targets, 5);
    assert!(eff_power > 100);
    assert!(!bonuses.is_empty());
    assert!(dojo.active_cutin.is_some(), "Dojo trial cast must trigger Cut-in");

    let mut total_hits = 0usize;
    for _ in 0..35 {
        dojo.tick(0.04);
        total_hits = total_hits.max(dojo.floating_texts.len());
    }
    let (cam, draws) = dojo.build_25d_battle_draws(0.45);
    let frame = renderer
        .render_scene_offscreen(
            &catalog,
            &mut mesh_cache,
            320,
            200,
            &cam,
            0.45,
            [0.05, 0.07, 0.13, 1.0],
            &draws,
        )
        .expect("render 3D dojo frame");
    assert!(frame.non_bg_pixels > 4000);
    assert!(total_hits >= 1);

    // 2. Verify all 4 schools' signature skills instantiate cleanly in the 3D Practice Dojo
    for (cid, sk_id) in [
        (ClassId::Lingxu, "lingxu_fengshen_seal"),
        (ClassId::Tianjian, "tianjian_triple_slash"),
        (ClassId::Xuanlei, "xuanlei_sky_thunder"),
        (ClassId::Jishi, "jishi_revive_dew"),
    ] {
        let (mut d, _, _, _, _) = BattleClientState::build_skill_dojo_preview(
            data.clone(),
            catalog.clone(),
            cid,
            sk_id,
            BTreeMap::new(),
        )
        .expect("dojo preview for school");
        d.tick(0.12);
        assert!(!d.drain_pending_sfx().is_empty(), "Dojo preview for '{sk_id}' must trigger SFX");
    }
}
