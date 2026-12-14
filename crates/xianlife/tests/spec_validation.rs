//! Positive & negative startup invariant tests for `life_skills.toml` and `xianlife::spec`.

use game_data::GameData;
use xianlife::ports::{BattleKind, LifeSkillKind};
use xianlife::spec::validate::validate_spec;
use xianlife::spec::{
    find_battle_vigor_rule, find_recipe, load_embedded_spec, parse_spec_unchecked,
    embedded_life_skills_toml,
};
use xianlife::LifeError;

fn embedded_game_data() -> GameData {
    GameData::load_embedded().expect("embedded GameData must be valid")
}

#[test]
fn embedded_life_skills_spec_validates_cleanly_against_game_data() {
    let data = embedded_game_data();
    let spec = load_embedded_spec(&data).expect("embedded life_skills.toml must pass all redlines");

    assert_eq!(spec.vigor.min, 0);
    assert_eq!(spec.vigor.max, 1000);
    assert_eq!(spec.vigor.offline_regen_per_hour, 0);
    assert_eq!(spec.vigor.talisman.craft_vigor_cost, 100);
    assert_eq!(spec.vigor.talisman.restore_vigor, 80);
    assert_eq!(spec.vigor.talisman.daily_use_limit, 5);
    assert!(!spec.vigor.talisman.grants_life_score);
    assert_eq!(spec.ranking.cycle_days, 7);
    assert_eq!(spec.ranking.epoch_rollover_retain_bps, 0);

    let gw = find_battle_vigor_rule(&spec, BattleKind::GuildWar).expect("guild_war rule");
    assert_eq!((gw.win_gain, gw.loss_penalty), (80, 35));

    let forge = find_recipe(&spec, "forge_equip_standard").expect("forge recipe");
    assert_eq!(forge.profession, LifeSkillKind::EquipForge);
    assert_eq!(forge.vigor_cost, 80);

    let fuse = find_recipe(&spec, "tame_fuse_pets").expect("fuse recipe");
    assert_eq!(fuse.profession, LifeSkillKind::BeastTaming);
    assert_eq!(fuse.vigor_cost, 110);
}

#[test]
fn rejects_monopolistic_top1_bonus_above_1500_bps() {
    let data = embedded_game_data();
    let mut spec = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec.ranking.hard_cap_bps = 3500;
    spec.ranking.tiers[0].bonus_bps = 3500;

    let err = validate_spec(&spec, &data).expect_err("must reject monopolistic top1 bonus");
    assert!(matches!(err, LifeError::SpecInvariant(_)));
}

#[test]
fn rejects_unattractive_low_top1_bonus() {
    let data = embedded_game_data();
    let mut spec = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec.ranking.tiers[0].bonus_bps = 800;

    let err = validate_spec(&spec, &data).expect_err("must reject too-low top1 bonus");
    assert!(matches!(err, LifeError::SpecInvariant(_)));
}

#[test]
fn rejects_steep_top1_to_top10_gap_monopoly() {
    let data = embedded_game_data();
    let mut spec = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec.ranking.tiers[2].bonus_bps = 900; // Top1 1500 vs Top10 900 -> 600 bps gap > 350

    let err = validate_spec(&spec, &data).expect_err("must reject steep top1-top10 gap");
    assert!(matches!(err, LifeError::SpecInvariant(_)));
}

#[test]
fn rejects_zero_vigor_cost_or_unknown_material_reference() {
    let data = embedded_game_data();
    let mut spec_zero = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec_zero.recipes[0].vigor_cost = 0;
    assert!(matches!(
        validate_spec(&spec_zero, &data),
        Err(LifeError::SpecInvariant(_))
    ));

    let mut spec_bad_mat = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec_bad_mat.recipes[0]
        .materials
        .push(xianlife::spec::RecipeMaterialReq {
            item_id: "mat_nonexistent_ghost_ore".into(),
            count: 1,
        });
    assert!(matches!(
        validate_spec(&spec_bad_mat, &data),
        Err(LifeError::SpecInvariant(_))
    ));
}

#[test]
fn rejects_zero_loss_talisman_arbitrage_and_talisman_score_farming() {
    let data = embedded_game_data();
    let mut spec_arb = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec_arb.vigor.talisman.restore_vigor = spec_arb.vigor.talisman.craft_vigor_cost;
    assert!(matches!(
        validate_spec(&spec_arb, &data),
        Err(LifeError::SpecInvariant(_))
    ));

    let mut spec_score = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec_score.vigor.talisman.grants_life_score = true;
    assert!(matches!(
        validate_spec(&spec_score, &data),
        Err(LifeError::SpecInvariant(_))
    ));
}

#[test]
fn rejects_hard_lock_pet_book_or_elixir_double_yield() {
    let data = embedded_game_data();
    let mut spec_lock = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec_lock.beast_taming.min_protected_slot_weight_bps = 0;
    assert!(matches!(
        validate_spec(&spec_lock, &data),
        Err(LifeError::SpecInvariant(_))
    ));

    let mut spec_elixir = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    let elixir = spec_elixir
        .recipes
        .iter_mut()
        .find(|r| r.id == "alchemy_elixir_pet_upgrade")
        .expect("elixir recipe");
    elixir.allow_double_yield = true;
    assert!(matches!(
        validate_spec(&spec_elixir, &data),
        Err(LifeError::SpecInvariant(_))
    ));
}

#[test]
fn rejects_missing_battle_kind_or_multi_profession_bypass() {
    let data = embedded_game_data();
    let mut spec_missing = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec_missing.vigor.battle_rules.pop();
    assert!(matches!(
        validate_spec(&spec_missing, &data),
        Err(LifeError::SpecInvariant(_))
    ));

    let mut spec_multi = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    spec_multi.profession.max_active_professions = 2;
    assert!(matches!(
        validate_spec(&spec_multi, &data),
        Err(LifeError::SpecInvariant(_))
    ));
}

#[test]
fn rejects_non_7day_cycle_or_nonzero_rank_carryover() {
    let data = embedded_game_data();
    let mut bad_days = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    bad_days.ranking.cycle_days = 14;
    assert!(matches!(validate_spec(&bad_days, &data), Err(LifeError::SpecInvariant(_))));

    let mut bad_retain = parse_spec_unchecked(&embedded_life_skills_toml()).expect("parse");
    bad_retain.ranking.epoch_rollover_retain_bps = 6_000;
    assert!(matches!(validate_spec(&bad_retain, &data), Err(LifeError::SpecInvariant(_))));
}
