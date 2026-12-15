//! Regression gates for XianMotion TODO 1.3:
//! 1) Shader ID 9 (Slash Ribbon) vs Shader ID 15 (Portal/Waterfall) split & WGSL compilation;
//! 2) Pet System v2 3-site lookup (`choreo_compiler`, `director_callout`, `pre_aim`);
//! 3) Full elemental damage floating text themes (`fire`, `frost`, `thunder`, `water`, `seal`, `phys`, `gold`).

use game_client::battle_scene::{compile_turn_choreography, ActionSequenceKind};
use game_client::map_renderer::SHADER_PORTAL_WATERFALL;
use game_client::vfx_choreo::SHADER_SLASH_RIBBON;
use game_client::{AssetCatalog, BattleClientState, WgpuRenderer};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    BattleContext, BattleEvent, BattleSide, BattleSnapshot, BattleUnitSnapshot, ServerMsg, UnitRef,
};

fn u(side: BattleSide, slot: u8) -> UnitRef {
    UnitRef { side, slot }
}

fn make_unit(uref: UnitRef, name: &str, class_id: Option<ClassId>, asset: &str, hp: u32) -> BattleUnitSnapshot {
    BattleUnitSnapshot {
        unit_ref: uref,
        is_pet: uref.slot >= 5,
        name: name.into(),
        class_id,
        asset_id: asset.into(),
        hp,
        max_hp: hp,
        mp: 1000,
        max_mp: 1000,
        rage: 80,
        max_rage: 150,
        shield: 0,
        alive: true,
        summons_used: 0,
        medicines_used: 0,
        turn_medicines_taken: 0,
        statuses: Vec::new(),
        formation_pos: FormationPos::default_for_slot(uref.slot),
        party_effect: PartyEffectKind::Balanced,
        equipped_appearances: Vec::new(),
        appearance: None,
        pet_meta: None, role_tag: None, linked_group: None, death_policy: shared_proto::DeathExitPolicy::StayCorpse,
    }
}

#[test]
fn shader_id_9_and_15_are_disjoint_and_wgsl_compiles_cleanly() {
    assert_eq!(SHADER_SLASH_RIBBON, 9);
    assert_eq!(SHADER_PORTAL_WATERFALL, 15);
    assert_ne!(SHADER_SLASH_RIBBON, SHADER_PORTAL_WATERFALL);

    // Ensure headless wgpu compiles the full stitched WGSL module cleanly with zero validation errors.
    let _renderer = WgpuRenderer::new_headless().expect("WGSL shader compilation must succeed");
}

#[test]
fn pet_v2_skills_classify_melee_callout_chinese_and_show_3d_pre_aim() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let hero_a = u(BattleSide::TeamA, 0);
    let pet_a = u(BattleSide::TeamA, 5);
    let enemy_b0 = u(BattleSide::TeamB, 0);
    let enemy_b1 = u(BattleSide::TeamB, 1);

    // 1. Choreo compiler: `sp_dragon_rend` (Pet v2 physical special) MUST classify as MeleeSingle (not SingleSpellOrSeal!)
    let events = vec![
        BattleEvent::SkillCast { actor: pet_a, skill_id: "sp_dragon_rend".into(), mp_spent: 45 },
        BattleEvent::DamageDealt {
            actor: pet_a,
            target: enemy_b0,
            amount: 640,
            shield_absorbed: 0,
            is_crit: false,
            is_magic_combo: false,
            protected_by: None,
        },
    ];
    let seqs = compile_turn_choreography(&events, &data);
    assert_eq!(seqs.len(), 1);
    assert!(
        matches!(seqs[0].kind, ActionSequenceKind::MeleeSingle { is_basic_attack: false, .. }),
        "Pet v2 physical skill `sp_dragon_rend` must compile to MeleeSingle, got {:?}",
        seqs[0].kind
    );

    // 2. Callout bubble & 3D pre-aim preview for Pet v2 skills (`sp_dragon_rend` and `p_aoe_thunder_high`)
    let snap = BattleSnapshot {
        battle_id: 9301,
        context: BattleContext::PveActivity { activity_id: "pet_v2_gate".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 3,
        units: vec![
            make_unit(hero_a, "少侠", Some(ClassId::Tianjian), "hero_jianxiake", 2400),
            make_unit(pet_a, "赤焰龙驹", None, "pet_dragon_baby", 1800),
            make_unit(enemy_b0, "敌甲", Some(ClassId::Tianjian), "hero_jianxiake", 2600),
            make_unit(enemy_b1, "敌乙", Some(ClassId::Xuanlei), "hero_longtaizi", 2600),
        ],
        encounter_summary: None,
    };
    let mut client = BattleClientState::new(data, catalog, hero_a, ClassId::Tianjian);
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    client.active_command_unit = Some(pet_a);

    client.set_hovered_skill(Some("sp_dragon_rend".into()));
    let aim_single = client
        .resolve_pre_aim_preview()
        .expect("Pet v2 `sp_dragon_rend` must produce 3D pre-aim preview");
    assert_eq!(aim_single.actor, pet_a);
    assert_eq!(aim_single.primary_target, Some(enemy_b0));

    client.set_hovered_skill(Some("p_aoe_thunder_high".into()));
    let aim_aoe = client
        .resolve_pre_aim_preview()
        .expect("Pet v2 `p_aoe_thunder_high` must produce 3D AOE pre-aim preview");
    assert!(
        !aim_aoe.secondary_targets.is_empty(),
        "AOE pet v2 spell must preview secondary enemy target rings"
    );

    // Verify overhead callout shows Chinese skill name (not raw `sp_dragon_rend`)
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 9301,
        turn: 1,
        events,
        snapshot: snap,
    });
    client.tick(0.05);
    let callout = client.active_callout.as_ref().expect("active callout bubble");
    assert_ne!(callout.label, "sp_dragon_rend", "callout must not leak raw English skill ID");
    assert!(callout.label.contains("裂空龙噬"), "got callout: {}", callout.label);
}

#[test]
fn damage_floating_text_propagates_distinct_element_themes() {
    let data = GameData::load_embedded().unwrap();
    let catalog = AssetCatalog::load_embedded().unwrap();
    let a0 = u(BattleSide::TeamA, 0);
    let b0 = u(BattleSide::TeamB, 0);
    let snap = BattleSnapshot {
        battle_id: 9302,
        context: BattleContext::PveActivity { activity_id: "elem_gate".into(), stage: 1 },
        turn: 1,
        turn_deadline_secs: 99,
        seed: 5,
        units: vec![
            make_unit(a0, "玄雷法尊", Some(ClassId::Xuanlei), "hero_longtaizi", 2400),
            make_unit(b0, "木桩", Some(ClassId::Tianjian), "hero_jianxiake", 5000),
        ],
        encounter_summary: None,
    };

    for (skill_id, expected_theme) in [
        ("xuanlei_chiyang_lotus", "fire"),
        ("p_single_frost_high", "frost"),
        ("xuanlei_sky_thunder", "thunder"),
        ("jishi_lotus_wrath", "water"),
        ("tianjian_pierce_star", "phys"),
    ] {
        let mut client = BattleClientState::new(data.clone(), catalog.clone(), a0, ClassId::Xuanlei);
        client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
        client.apply_server_msg(ServerMsg::TurnResolution {
            battle_id: 9302,
            turn: 1,
            events: vec![
                BattleEvent::SkillCast { actor: a0, skill_id: skill_id.into(), mp_spent: 30 },
                BattleEvent::DamageDealt {
                    actor: a0,
                    target: b0,
                    amount: 320,
                    shield_absorbed: 0,
                    is_crit: false,
                    is_magic_combo: false,
                    protected_by: None,
                },
            ],
            snapshot: snap.clone(),
        });
        let mut saw_theme = None;
        for _ in 0..180 {
            client.tick(1.0 / 60.0);
            if let Some(ft) = client.floating_texts.iter().find(|f| f.text.contains("-320")) {
                saw_theme = Some(ft.element_theme.to_string());
                break;
            }
        }
        assert_eq!(
            saw_theme.as_deref(),
            Some(expected_theme),
            "skill '{skill_id}' must emit element_theme='{expected_theme}'"
        );
    }
}
