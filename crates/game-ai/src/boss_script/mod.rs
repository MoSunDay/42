//! Declarative Boss Scripts and XianTier (`1★ 戊-` .. `7★ 甲+`) encounter builders for:
//! 五岳诛邪, 九重问道塔, 太虚秘境, 论道演武, and 万灵栖境整点明雷护灵使团.

pub mod convoy_sparring;
pub mod eval;
pub mod five_peaks;
pub mod realm_encounters;
pub mod tower;
pub mod types;
pub mod unit_builder;

pub use convoy_sparring::{
    build_convoy_escort_core_unit, build_convoy_raider_encounter_with_star,
    build_dao_sparring_encounter_with_star, decide_convoy_raider_turn, pick_sparring_trial_kind,
};
pub use five_peaks::{
    build_five_peaks_encounter, build_five_peaks_encounter_with_star, five_peaks_stage_summary,
};
pub use realm_encounters::{
    build_dao_sparring_squad_with_star, build_pet_realm_guardian_squad_with_star,
    build_taixu_encounter_with_star, build_taixu_labyrinth_encounter_with_star,
};
pub use tower::{
    build_tower_floor_encounter_with_star, build_tower_guardian_encounter,
    build_tower_guardian_encounter_with_star, tower_floor_affix, TOWER_GUARDIAN_FLOORS,
};
pub use types::{
    BossActionDirective, BossRule, BossScript, BossScriptRuntime, BossTargetPolicy, BossTrigger,
};
