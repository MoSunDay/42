//! High-challenge Smart NPC AI for 二十八宿 (`NpcAiTier::Elite`) and 六十四卦
//! (`NpcAiTier::HexagramSovereign`), driven uniformly by `crates/xiantier` (`1★ 戊-` .. `7★ 甲+`).
//!
//! Strictly fair ("真聪明、不作弊"): `PlayerTelemetryTracker` observes ONLY public past
//! `BattleEvent`s and public battlefield state, NEVER inspecting unrevealed opponent commands.

pub mod hexagram;
pub mod hexagram_counter;
pub mod star_mansion;
pub mod telemetry;

pub use hexagram::{
    build_hexagram_encounter_with_star, build_hexagram_sovereign_squad,
    build_hexagram_sovereign_squad_with_star,
    decide_hexagram_sovereign_turn, decide_hexagram_sovereign_turn_with_star,
    HexagramEncounterKind,
};
pub use star_mansion::{
    build_star_mansion_encounter_with_star, build_star_mansion_squad,
    build_star_mansion_squad_with_star, decide_star_mansion_turn,
    decide_star_mansion_turn_with_star, StarMansionFormation,
};
pub use telemetry::PlayerTelemetryTracker;

/// Ensure daily PVE enemy summons never roll `幽冥魂` so 100% of PVE summons exit immediately on death.
pub fn strip_wraith_from_npc_pets(unit: &mut game_core::BattleUnitInit) {
    for entry in &mut unit.pet_roster {
        entry
            .pet
            .skills
            .retain(|sk| !sk.starts_with("p_undying_wraith"));
    }
    unit.pet_skills
        .retain(|sk| !sk.starts_with("p_undying_wraith"));
}
