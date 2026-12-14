//! Pure-functional walking hidden-encounter step accumulator & TeamB roster builder
//! for the dedicated Pet Progression Realm (`L01` 万灵栖境).

use game_core::{
    apply_npc_equipment_bonus, build_wild_pet_unit_init, compute_character_base_stats,
    generate_npc_random_equipment, roll_hidden_encounter_wild_pet_count, roll_wild_random_pet,
    BattleUnitInit, DeterministicRng,
};
use game_data::{ClassId, GameData, Grade, PetRealmConfig};
use shared_proto::{BattleSide, CombatStats, GameErrorCode, UnitRef};

/// Maximum authoritative walking steps credited per single validated `MoveTo` packet
/// (blocks teleport/rubberband step inflation while permitting normal diagonal/short hops).
pub const MAX_VERIFIED_STEPS_PER_MOVE: u16 = 4;

/// Result of evaluating a validated move against the hidden-encounter accumulator curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepEvalOutcome {
    pub steps_after: u16,
    pub triggered: bool,
    pub aura_pct: u8,
    pub trigger_seed: u64,
}

/// Constructed TeamB enemies (wild catchable summons + moderate realm guard mobs).
#[derive(Debug, Clone)]
pub struct HiddenEncounterRoster {
    pub units: Vec<BattleUnitInit>,
    pub wild_pet_count: usize,
}

/// Compute verified Manhattan walking distance clipped to `[0, MAX_VERIFIED_STEPS_PER_MOVE]`.
/// Stationary packets (`old_pos == new_pos`) strictly yield `0`.
pub const fn compute_verified_steps(old_pos: (u16, u16), new_pos: (u16, u16)) -> u16 {
    let dx = old_pos.0.abs_diff(new_pos.0);
    let dy = old_pos.1.abs_diff(new_pos.1);
    let dist = dx.saturating_add(dy);
    if dist > MAX_VERIFIED_STEPS_PER_MOVE {
        MAX_VERIFIED_STEPS_PER_MOVE
    } else {
        dist
    }
}

/// Determine whether a tile's MapData v2 region kinds qualify for hidden encounters.
/// Safe regions (e.g. `plaza` 「御灵驿站」) strictly take precedence and always return `false`.
pub fn is_encounter_tile(spec: &PetRealmConfig, region_kinds: &[String]) -> bool {
    if region_kinds.is_empty() {
        return false;
    }
    if region_kinds
        .iter()
        .any(|k| spec.safe_region_kinds.iter().any(|safe| safe == k))
    {
        return false;
    }
    region_kinds
        .iter()
        .any(|k| spec.encounter_region_kinds.iter().any(|enc| enc == k))
}

/// Compute smooth spiritual aura progress percentage (`0..=100`) from accumulated steps.
pub fn compute_hidden_step_aura_pct(steps: u16, grace_steps: u16, pity_steps: u16) -> u8 {
    if steps == 0 || pity_steps == 0 {
        return 0;
    }
    if steps >= pity_steps {
        return 100;
    }
    let scaled = if steps < grace_steps && grace_steps > 0 {
        // Gentle 0..=25% buildup during grace protection steps
        (u32::from(steps) * 25) / u32::from(grace_steps)
    } else {
        let span = u32::from(pity_steps.saturating_sub(grace_steps).max(1));
        let over = u32::from(steps.saturating_sub(grace_steps));
        25 + (over * 74) / span
    };
    scaled.min(99) as u8
}

/// Pure deterministic evaluation of `delta_steps` validated steps starting from `prev_steps`.
/// Evaluates step-by-step so multi-tile hops obey exact `[grace_steps, pity_steps]` probabilities.
pub fn evaluate_step_trigger(
    data: &GameData,
    prev_steps: u16,
    delta_steps: u16,
    seed: u64,
) -> StepEvalOutcome {
    let cfg = &data.pet_realm.hidden_encounter;
    if delta_steps == 0 {
        return StepEvalOutcome {
            steps_after: prev_steps,
            triggered: false,
            aura_pct: compute_hidden_step_aura_pct(prev_steps, cfg.grace_steps, cfg.pity_steps),
            trigger_seed: 0,
        };
    }

    let mut rng = DeterministicRng::new(seed);
    let mut cur = prev_steps;
    for _ in 0..delta_steps {
        cur = cur.saturating_add(1);
        if game_core::roll_pet_realm_hidden_step_trigger(cfg, cur, &mut rng) {
            let trigger_seed = rng.next_u64() ^ seed.rotate_left(17) ^ 0xA5A5_5A5A_1357_9BDF;
            return StepEvalOutcome {
                steps_after: 0,
                triggered: true,
                aura_pct: 0,
                trigger_seed,
            };
        }
    }

    StepEvalOutcome {
        steps_after: cur,
        triggered: false,
        aura_pct: compute_hidden_step_aura_pct(cur, cfg.grace_steps, cfg.pity_steps),
        trigger_seed: 0,
    }
}

fn scale_hidden_mob_stats(
    mut s: CombatStats,
    hp_m: f32,
    atk_m: f32,
    def_m: f32,
    spd_m: f32,
) -> CombatStats {
    s.hp = ((s.hp as f32) * hp_m).round().max(320.0) as u32;
    s.patk = ((s.patk as f32) * atk_m).round().max(100.0) as u32;
    s.matk = ((s.matk as f32) * atk_m).round().max(100.0) as u32;
    s.pdef = ((s.pdef as f32) * def_m).round().max(85.0) as u32;
    s.mdef = ((s.mdef as f32) * def_m).round().max(85.0) as u32;
    s.spd = ((s.spd as f32) * spd_m).round().max(100.0) as u32;
    s
}

/// Build the full `TeamB` roster for an `L01` hidden walking encounter:
/// - Probabilistically spawns `0`, `1`, or rare `2` wild catchable summons on front-row pet slots
///   (`5`, `6`) with completely random species, `[58, 130]` aptitude, and random skills.
/// - Fills `2..=5` back-row slots (`0..mob_count`) with moderate-difficulty realm beasts/cultivators
///   scaled to `party_size` (`1..=5`), making hidden encounters brisk and friendly to HP-control capture.
pub fn build_hidden_encounter_team_b(
    data: &GameData,
    party_size: usize,
    lure_active: bool,
    seed: u64,
) -> Result<HiddenEncounterRoster, GameErrorCode> {
    let mut rng = DeterministicRng::new(seed ^ 0x51A9_2E17_C4D3_88F1);
    let clamped_party = party_size.clamp(1, 5);
    let wild_count = usize::from(roll_hidden_encounter_wild_pet_count(
        &data.pet_realm.hidden_encounter,
        lure_active,
        &mut rng,
    ));

    // Moderate back-row realm spirit guardians scaling smoothly with party size (2..=5)
    let mob_count = match clamped_party {
        1 => 2,
        2 => 3,
        3 => 3,
        4 => 4,
        _ => 5,
    }
    .max(wild_count.max(1));

    const MOB_TEMPLATES: [(&str, ClassId, &str, f32, f32, f32, f32); 5] = [
        ("青林灵卫", ClassId::Tianjian, "hero_jianxiake_xuanwu", 0.68, 0.64, 0.66, 0.80),
        ("碧潭御雷灵", ClassId::Xuanlei, "hero_longtaizi", 0.64, 0.64, 0.64, 0.78),
        ("幽篁幻灵", ClassId::Lingxu, "hero_lingxugong", 0.62, 0.60, 0.64, 0.84),
        ("百草灵童", ClassId::Jishi, "hero_xuancaie", 0.66, 0.58, 0.68, 0.76),
        ("炎石护兽卫", ClassId::Tianjian, "mob_rune_golem", 0.72, 0.66, 0.70, 0.74),
    ];

    let mut units = Vec::with_capacity(mob_count + wild_count);

    for slot in 0..mob_count {
        let pick = (rng.next_u64() as usize + slot) % MOB_TEMPLATES.len();
        let (title, class_id, asset, hp_m, atk_m, def_m, spd_m) = MOB_TEMPLATES[pick];
        let base = compute_character_base_stats(data, class_id).map_err(|e| e.error_code())?;
        let equip_seed = seed
            ^ ((slot as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93))
            ^ 0x3377_99BB_DDF0_1234;
        let loadout = generate_npc_random_equipment(
            data,
            equip_seed,
            &[Grade::Wu, Grade::Ding],
            8,
            0.10,
        );
        let scaled = apply_npc_equipment_bonus(
            scale_hidden_mob_stats(base, hp_m, atk_m, def_m, spd_m),
            &loadout.stat_bonus,
        );
        let mut u = BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamB,
                slot: slot as u8,
            },
            title,
            class_id,
            asset,
            scaled,
        )
        .with_equipped_appearances(loadout.appearances);
        u.initial_rage = 15;
        units.push(u);
    }

    // Wild catchable summons stand in front-row pet slots 5..5+wild_count
    for idx in 0..wild_count {
        let ephemeral_pet_id = 900_000_000u64 + (seed & 0x0FFF_FFFF) + (idx as u64);
        let wild_pet = roll_wild_random_pet(data, ephemeral_pet_id, &mut rng)
            .map_err(|e| e.error_code())?;
        let uref = UnitRef {
            side: BattleSide::TeamB,
            slot: (5 + idx) as u8,
        };
        let wild_unit = build_wild_pet_unit_init(data, uref, wild_pet, false)
            .map_err(|e| e.error_code())?;
        units.push(wild_unit);
    }

    Ok(HiddenEncounterRoster {
        units,
        wild_pet_count: wild_count,
    })
}
