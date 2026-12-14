//! Verification for TODO #16 (`agent-fleet`): Pre-World-Guild-War Pet System v2 preparation planner.

use agent_fleet::{plan_pre_war_pet_prep, summarize_fleet_pet_prep};
use game_core::evaluate_pet_rating;
use game_data::{ClassId, GameData, PetRole};
use shared_proto::{CharSnapshot, ClientMsg, CombatStats, PetBookStack, PetSnapshot};

fn mk_pet(
    data: &GameData,
    pet_id: u64,
    arch: &str,
    aptitude: u16,
    skills: Vec<&str>,
    burn_active: bool,
) -> PetSnapshot {
    let sv: Vec<String> = skills.into_iter().map(str::to_string).collect();
    let (bd, grade) = evaluate_pet_rating(data, aptitude, &sv);
    PetSnapshot {
        pet_id,
        archetype_id: arch.into(),
        name: format!("灵兽#{pet_id}"),
        role: PetRole::PhysicalBurst,
        grade,
        aptitude,
        traits: Vec::new(),
        skills: sv,
        rating_score: bd.total_score,
        rating_breakdown: bd,
        generation: 1,
        burn_active,
        burn_war_epoch: if burn_active { Some(1) } else { None },
        stats: CombatStats::default(),
        loadout_slot: None,
        tradable: grade.is_tradable() && !burn_active,
    }
}

#[test]
fn fleet_pet_prep_plans_books_fusion_pills_loadout_and_optional_war_burn() {
    let data = GameData::load_embedded().expect("GameData");
    let snap = CharSnapshot {
        char_id: 42,
        name: "帮战主力".into(),
        class_id: ClassId::Tianjian,
        sect_chosen: true,
        hero_asset_id: "hero_jianxiake".into(),
        appearance: Default::default(),
        unlocked_skills: Vec::new(),
        skill_points_total: 6,
        talents: Vec::new(),
        stats: CombatStats::default(),
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        silver: 60_000,
        guild_id: Some(1),
        guild_name: Some("青云盟".into()),
        equipment: Vec::new(),
        artifacts: Vec::new(),
        pets: vec![
            mk_pet(
                &data,
                1,
                "pet_cangyuan_chi",
                118,
                vec!["p_phys_combo_high", "p_phys_crit_low", "sp_dragon_rend"],
                false,
            ),
            mk_pet(
                &data,
                2,
                "pet_jiuwei_fox",
                105,
                vec!["p_magic_amp_low", "p_aoe_flame_low", "sp_ninefold_flare"],
                false,
            ),
            mk_pet(
                &data,
                3,
                "pet_yunling",
                102,
                vec!["p_swift_low", "p_perception_low", "sp_gale_purify"],
                false,
            ),
        ],
        gems: Vec::new(),
        medicines: Vec::new(),
        spirit_anchor_jades: 0,
        burn_renewal_elixirs: 0,
        crafting_materials: Vec::new(),
        pet_upgrade_pills: 2,
        pet_skill_books: vec![PetBookStack {
            skill_id: "p_lifesteal_low".into(),
            count: 2,
        }],
        inventory: Default::default(),
        daily_quotas: Vec::new(),
        forge_sacrifice: Default::default(),
    };

    let safe_plan = plan_pre_war_pet_prep(&data, &snap, false);
    assert_eq!(safe_plan.planned_book_learns, 1);
    assert_eq!(safe_plan.planned_fusions, 1);
    assert_eq!(safe_plan.planned_pill_upgrades, 2);
    assert_eq!(safe_plan.planned_burn_ignitions, 0);
    assert!(!safe_plan
        .commands
        .iter()
        .any(|c| matches!(c, ClientMsg::IgnitePetBurn { .. })));

    let war_plan = plan_pre_war_pet_prep(&data, &snap, true);
    assert_eq!(war_plan.planned_burn_ignitions, 1);
    assert!(war_plan.commands.iter().any(|c| matches!(
        c,
        ClientMsg::IgnitePetBurn {
            pet_id: 1,
            confirmed: true
        }
    )));
    assert!(war_plan
        .commands
        .iter()
        .any(|c| matches!(c, ClientMsg::FusePets { main_pet_id: 2, sub_pet_id: 3 })));

    let summary = summarize_fleet_pet_prep(&[safe_plan, war_plan]);
    assert_eq!(summary.agents_evaluated, 2);
    assert_eq!(summary.total_fusions_planned, 2);
    assert_eq!(summary.total_pills_planned, 4);
    assert_eq!(summary.total_burns_planned, 1);
}
