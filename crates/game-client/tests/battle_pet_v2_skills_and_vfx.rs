//! End-to-end verification for TODO #15:
//! - 10v10 battle active pet skills (4 general active magic pairs + 8 active specials)
//! - Battle pet unit metadata (`pet_meta`: 9 skills, Tiangan grade, 3-factor rating, burn aura)
//! - Pure-code XianForge Pet Burn & Special Pet Skill VFX/SFX blueprints within 350 KB bundle budget

use std::path::Path;

use game_client::{AssetCatalog, BattleClientState, BlueprintBundle};
use game_core::{build_rated_pet, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData, Grade};
use shared_proto::{BattleContext, BattleEvent, BattleSide, CombatStats, ServerMsg, UnitRef};

fn hero_init(side: BattleSide, slot: u8, name: &str) -> BattleUnitInit {
    BattleUnitInit::hero(
        UnitRef { side, slot },
        name,
        ClassId::Tianjian,
        "hero_jianxiake",
        CombatStats {
            hp: 3000,
            mp: 1200,
            patk: 700,
            pdef: 460,
            matk: 400,
            mdef: 420,
            spd: 310,
            ..CombatStats::default()
        },
    )
}

#[test]
fn battle_client_exposes_all_4_general_and_8_special_active_pet_skills_plus_burn_aura_and_vfx() {
    let data = GameData::load_embedded().expect("GameData");
    let catalog = AssetCatalog::load_embedded().expect("AssetCatalog");

    // 1. Verify all 4 general active magic families (Low & High) + 8 active specials surface in skill buttons
    // Grouped into legal pet skill kits (<= 2 specials per pet, zero same-family Low/High overlap)
    let legal_active_kits: &[&[&str]] = &[
        &[
            "p_aoe_thunder_low",
            "p_aoe_flame_low",
            "p_single_frost_low",
            "p_single_rock_low",
            "sp_gale_purify",
            "sp_bastion_oath",
        ],
        &[
            "p_aoe_thunder_high",
            "p_aoe_flame_high",
            "p_single_frost_high",
            "p_single_rock_high",
            "sp_ninefold_flare",
            "sp_dragon_rend",
        ],
        &["sp_jade_aegis", "sp_blade_tempest"],
        &["sp_karma_duality", "sp_soul_siphon_strike"],
    ];
    for &chunk in legal_active_kits {
        let mut pet = build_rated_pet(
            &data,
            901,
            "pet_cangyuan_chi",
            116,
            chunk.iter().map(|s| s.to_string()).collect(),
            1,
        )
        .expect("build burned rated pet");
        pet.burn_active = true;
        pet.burn_war_epoch = Some(1);

        let mut h_a = hero_init(BattleSide::TeamA, 0, "青云主将");
        h_a = h_a.with_pet_roster(vec![pet.clone()]);
        let h_b = hero_init(BattleSide::TeamB, 0, "玄雷敌将");
        let engine = BattleEngine::new(
            BattleInitState {
                battle_id: 501,
                context: BattleContext::GuildWar {
                    war_epoch: 1,
                    map_id: "M06".into(),
                },
                seed: 42,
                turn_deadline_secs: 30,
                max_turns: 30,
                encounter_rules: Vec::new(),
                encounter_summary: None,
                units: vec![h_a, h_b],
            },
            &data,
        )
        .expect("BattleEngine");
        let snap = engine.snapshot();

        let pet_ref = UnitRef {
            side: BattleSide::TeamA,
            slot: 5,
        };
        let pet_snap = snap
            .units
            .iter()
            .find(|u| u.unit_ref == pet_ref)
            .expect("auto-deployed starter pet");
        let pet_asset_id = pet_snap.asset_id.clone();
        let meta = pet_snap.pet_meta.as_ref().expect("pet_meta must be populated");
        assert!(meta.burn_active, "burned pet flag must propagate to BattleUnitSnapshot");
        assert!(meta.grade.is_some());
        assert!(meta.rating_score > 0);
        assert_eq!(meta.skills.len(), chunk.len());

        let mut client = BattleClientState::new(
            data.clone(),
            catalog.clone(),
            UnitRef {
                side: BattleSide::TeamA,
                slot: 0,
            },
            ClassId::Tianjian,
        );
        client.apply_server_msg(ServerMsg::BattleStart(snap));

        let buttons = client.skill_buttons_for_unit(pet_ref);
        assert_eq!(
            buttons.len(),
            chunk.len(),
            "every active pet skill in chunk must appear in command buttons"
        );
        for sid in chunk {
            let btn = buttons
                .iter()
                .find(|b| b.skill_id == *sid)
                .unwrap_or_else(|| panic!("missing active pet button for {sid}"));
            assert!(btn.enabled, "healthy pet with full MP must be able to cast {sid}");
        }

        // Verify 2.5D battlefield draws light up burned pet with potential_ignited flame glow + aura ring
        let (_cam, draws) = client.build_25d_battle_draws(0.5);
        assert!(
            draws.iter().any(|d| d.asset_id == pet_asset_id && d.potential_ignited),
            "burned pet ({pet_asset_id}) must emit potential_ignited flame aura in 2.5D battlefield draws",
        );
    }

    // 2. Verify casting special pet skills triggers dedicated VFX + SFX + Cut-in
    let mut pet = build_rated_pet(
        &data,
        902,
        "pet_cangyuan_chi",
        118,
        vec!["sp_dragon_rend".into(), "sp_karma_duality".into()],
        1,
    )
    .expect("special pet");
    pet.grade = Grade::Jia;
    let h_a = hero_init(BattleSide::TeamA, 0, "青云主将").with_pet_roster(vec![pet]);
    let h_b = hero_init(BattleSide::TeamB, 0, "玄雷敌将");
    let engine = BattleEngine::new(
        BattleInitState {
            battle_id: 502,
            context: BattleContext::PveActivity {
                activity_id: "dao_sparring".into(),
                stage: 1,
            },
            seed: 99,
            turn_deadline_secs: 30,
            max_turns: 30,
                encounter_rules: Vec::new(),
                encounter_summary: None,
            units: vec![h_a, h_b],
        },
        &data,
    )
    .unwrap();
    let snap = engine.snapshot();
    let mut client = BattleClientState::new(
        data.clone(),
        catalog.clone(),
        UnitRef {
            side: BattleSide::TeamA,
            slot: 0,
        },
        ClassId::Tianjian,
    );
    client.apply_server_msg(ServerMsg::BattleStart(snap.clone()));
    client.apply_server_msg(ServerMsg::TurnResolution {
        battle_id: 502,
        turn: 1,
        events: vec![
            BattleEvent::SkillCast {
                actor: UnitRef {
                    side: BattleSide::TeamA,
                    slot: 5,
                },
                skill_id: "sp_dragon_rend".into(),
                mp_spent: 75,
            },
            BattleEvent::SkillCast {
                actor: UnitRef {
                    side: BattleSide::TeamA,
                    slot: 5,
                },
                skill_id: "sp_karma_duality".into(),
                mp_spent: 85,
            },
        ],
        snapshot: snap,
    });
    for _ in 0..40 {
        client.tick(0.15);
    }
    assert!(
        client.vfx_history.iter().any(|v| v == "vfx_pet_dragon_rend"),
        "sp_dragon_rend must dispatch vfx_pet_dragon_rend, got {:?}",
        client.vfx_history
    );
    assert!(
        client.vfx_history.iter().any(|v| v == "vfx_pet_karma_duality"),
        "sp_karma_duality must dispatch vfx_pet_karma_duality, got {:?}",
        client.vfx_history
    );
    assert!(
        client.sfx_history.iter().any(|s| s == "sfx_pet_dragon_rend")
            && client.sfx_history.iter().any(|s| s == "sfx_pet_karma_duality"),
        "pet special VFX must dispatch dedicated pet SFX, got {:?}",
        client.sfx_history
    );
}

#[test]
fn new_pet_vfx_and_sfx_blueprints_compile_and_stay_within_bundle_budget() {
    let catalog = AssetCatalog::load_embedded().expect("catalog");
    for vid in [
        "vfx_pet_burn_aura",
        "vfx_pet_dragon_rend",
        "vfx_pet_karma_duality",
        "vfx_pet_nirvana_ember",
    ] {
        let model = catalog
            .compile_visual(vid)
            .unwrap_or_else(|e| panic!("VFX {vid} failed to compile: {e}"));
        assert!(model.triangle_count() > 50, "VFX {vid} has too few tris");
    }
    let pcm = catalog
        .synthesize_audio("sfx_pet_burn_ignite", 0)
        .expect("sfx_pet_burn_ignite must synthesize");
    assert!(pcm.left.len() > 2000);

    let bundle = BlueprintBundle::build_from_embedded();
    let json = bundle.to_compact_json().expect("bundle json");
    assert!(
        json.len() < 350 * 1024,
        "Blueprint bundle exceeded 350 KB budget: {} bytes",
        json.len()
    );

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().unwrap().parent().unwrap();
    let battle_summon = std::fs::read_to_string(
        root.join("crates/game-client/src/ui/ui_battle_summon.rs"),
    )
    .unwrap();
    let overlay_battle = std::fs::read_to_string(
        root.join("crates/game-client/src/platform/web/overlay_battle.rs"),
    )
    .unwrap();
    assert!(battle_summon.contains("burn_active") && battle_summon.contains("skills"));
    assert!(overlay_battle.contains("pet_burn_active"));
}
