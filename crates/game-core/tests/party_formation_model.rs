use game_core::{
    apply_party_effect_to_stats, apply_preset_positions, compute_character_base_stats,
    default_formation_slots, move_or_swap_formation_pos, next_available_formation_pos,
    resolve_formation_world_coords, resolve_party_effect_modifiers, resolve_pet_follow_pos,
    validate_formation_positions, PartyEffectModifiers,
};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{BattleSide, GameErrorCode};

#[test]
fn default_slots_are_all_balanced_and_support_free_placement_and_swap() {
    let data = GameData::load_embedded().expect("embedded data");
    let cfg = &data.party_formation;

    let slots = default_formation_slots(&data, 5);
    assert_eq!(slots.len(), 5);
    assert!(slots.iter().all(|s| s.effect == PartyEffectKind::Balanced));
    let positions: Vec<FormationPos> = slots.iter().map(|s| s.pos).collect();
    validate_formation_positions(cfg, &positions).expect("default preset valid");

    // Drag member 0 to empty front cell (2, 0)
    let moved = move_or_swap_formation_pos(cfg, &positions, 0, FormationPos::new(2, 0))
        .expect("move to open cell");
    assert_eq!(moved[0], FormationPos::new(2, 0));
    validate_formation_positions(cfg, &moved).expect("moved valid");

    // Drag member 0 onto occupied cell held by member 4 -> clean swap without overlap
    let target_of_4 = moved[4];
    let swapped = move_or_swap_formation_pos(cfg, &moved, 0, target_of_4).expect("swap");
    assert_eq!(swapped[0], target_of_4);
    assert_eq!(swapped[4], FormationPos::new(2, 0));
    validate_formation_positions(cfg, &swapped).expect("swapped valid");

    // Out-of-bounds, overlapping, and >5 party size are strictly rejected
    let err_oob = validate_formation_positions(cfg, &[FormationPos::new(5, 1)]).unwrap_err();
    assert_eq!(err_oob.error_code(), GameErrorCode::FormationPositionOutOfBounds);

    let err_oob_row = validate_formation_positions(cfg, &[FormationPos::new(2, 3)]).unwrap_err();
    assert_eq!(err_oob_row.error_code(), GameErrorCode::FormationPositionOutOfBounds);

    let err_overlap =
        validate_formation_positions(cfg, &[FormationPos::new(1, 1), FormationPos::new(1, 1)])
            .unwrap_err();
    assert_eq!(err_overlap.error_code(), GameErrorCode::FormationPositionOverlap);

    let err_full = validate_formation_positions(
        cfg,
        &[
            FormationPos::new(0, 0),
            FormationPos::new(1, 0),
            FormationPos::new(2, 0),
            FormationPos::new(3, 0),
            FormationPos::new(4, 0),
            FormationPos::new(0, 1),
        ],
    )
    .unwrap_err();
    assert_eq!(err_full.error_code(), GameErrorCode::PartyFull);

    // Next available slot skips occupied cells cleanly
    let next = next_available_formation_pos(&data, &[FormationPos::new(0, 1), FormationPos::new(1, 1)])
        .expect("next open slot");
    assert_eq!(next, FormationPos::new(2, 1));

    // All named presets validate cleanly
    for preset in &data.party_formation.presets {
        let p = apply_preset_positions(&data, &preset.id, 5).expect("preset valid");
        assert_eq!(p.len(), 5);
    }
}

#[test]
fn party_effects_enforce_bidirectional_tradeoffs_and_never_affect_pets() {
    let data = GameData::load_embedded().expect("embedded data");
    let base_hero = compute_character_base_stats(&data, ClassId::Tianjian).expect("hero stats");

    // Balanced -> 1.0x across the board
    let m_bal = resolve_party_effect_modifiers(&data, PartyEffectKind::Balanced, false);
    assert_eq!(m_bal, PartyEffectModifiers::NEUTRAL);
    assert_eq!(apply_party_effect_to_stats(base_hero, m_bal), base_hero);

    // Offense -> +15% dmg dealt AND +15% dmg taken
    let m_off = resolve_party_effect_modifiers(&data, PartyEffectKind::Offense, false);
    assert_eq!(m_off.dmg_dealt_pct, 15);
    assert_eq!(m_off.dmg_taken_pct, 15);
    assert!((m_off.dmg_dealt_mult - 1.15).abs() < 1e-5);
    assert!((m_off.dmg_taken_mult - 1.15).abs() < 1e-5);
    assert_eq!(apply_party_effect_to_stats(base_hero, m_off), base_hero);

    // DamageReduction -> -15% dmg taken AND -15% dmg dealt (only reduces output, not HP/SPD)
    let m_dr = resolve_party_effect_modifiers(&data, PartyEffectKind::DamageReduction, false);
    assert_eq!(m_dr.dmg_taken_pct, -15);
    assert_eq!(m_dr.dmg_dealt_pct, -15);
    assert!((m_dr.dmg_taken_mult - 0.85).abs() < 1e-5);
    assert!((m_dr.dmg_dealt_mult - 0.85).abs() < 1e-5);

    // Speed -> +11% SPD AND -32% HP (calibrated via 7,500-battle Monte Carlo sim)
    let m_spd = resolve_party_effect_modifiers(&data, PartyEffectKind::Speed, false);
    let s_spd = apply_party_effect_to_stats(base_hero, m_spd);
    assert!(s_spd.spd > base_hero.spd);
    assert!(s_spd.hp < base_hero.hp);
    assert_eq!(s_spd.spd, ((base_hero.spd as f32) * m_spd.spd_mult).round() as u32);
    assert_eq!(s_spd.hp, ((base_hero.hp as f32) * m_spd.hp_mult).round() as u32);

    // Vitality -> +45% HP AND -11% SPD (calibrated via 7,500-battle Monte Carlo sim)
    let m_vit = resolve_party_effect_modifiers(&data, PartyEffectKind::Vitality, false);
    let s_vit = apply_party_effect_to_stats(base_hero, m_vit);
    assert!(s_vit.hp > base_hero.hp);
    assert!(s_vit.spd < base_hero.spd);
    assert_eq!(s_vit.hp, ((base_hero.hp as f32) * m_vit.hp_mult).round() as u32);
    assert_eq!(s_vit.spd, ((base_hero.spd as f32) * m_vit.spd_mult).round() as u32);

    // Ironclad pet rule: ALL 5 effects strictly evaluate to NEUTRAL (1.0x) when is_pet == true
    for effect in PartyEffectKind::ALL {
        let pet_mods = resolve_party_effect_modifiers(&data, effect, true);
        assert_eq!(
            pet_mods,
            PartyEffectModifiers::NEUTRAL,
            "pet must never receive numeric modifiers from {:?}",
            effect
        );
        assert_eq!(apply_party_effect_to_stats(base_hero, pet_mods), base_hero);
    }
}

#[test]
fn pet_follows_owner_world_projection_has_zero_overlap_across_all_5x3_cells() {
    let data = GameData::load_embedded().expect("embedded data");
    let row_spacing = data.party_formation.row_spacing;
    let pet_offset = data.party_formation.pet_forward_offset;

    let dist3 = |a: [f32; 3], b: [f32; 3]| -> f32 {
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        let dz = a[2] - b[2];
        (dx * dx + dy * dy + dz * dz).sqrt()
    };

    // Even if heroes occupy ALL 15 cells on BOTH sides (30 heroes + 30 pets = 60 points),
    // every single pair of distinct anchors stays cleanly separated (> 0.65 world units)!
    let mut all_points: Vec<(String, [f32; 3])> = Vec::new();
    for side in [BattleSide::TeamA, BattleSide::TeamB] {
        for row in 0..3u8 {
            for col in 0..5u8 {
                let hero_pos = FormationPos::new(col, row);
                let pet_pos = resolve_pet_follow_pos(hero_pos);
                assert_eq!(pet_pos, hero_pos);

                let (h_xyz, h_yaw) =
                    resolve_formation_world_coords(side, hero_pos, false, row_spacing, pet_offset);
                let (p_xyz, p_yaw) =
                    resolve_formation_world_coords(side, pet_pos, true, row_spacing, pet_offset);
                assert_eq!(h_yaw, p_yaw);

                // Own pet must sit closer to its owner than to the hero directly in front (if row > 0)
                let owner_to_pet = dist3(h_xyz, p_xyz);
                if row > 0 {
                    let (front_hero_xyz, _) = resolve_formation_world_coords(
                        side,
                        FormationPos::new(col, row - 1),
                        false,
                        row_spacing,
                        pet_offset,
                    );
                    let pet_to_front_hero = dist3(p_xyz, front_hero_xyz);
                    assert!(
                        owner_to_pet < pet_to_front_hero,
                        "pet must pair visually closer to owner ({owner_to_pet:.3}) than front hero ({pet_to_front_hero:.3})"
                    );
                }

                all_points.push((format!("{side:?}-H({col},{row})"), h_xyz));
                all_points.push((format!("{side:?}-P({col},{row})"), p_xyz));
            }
        }
    }

    let mut min_dist = f32::MAX;
    for i in 0..all_points.len() {
        for j in (i + 1)..all_points.len() {
            let d = dist3(all_points[i].1, all_points[j].1);
            if d < min_dist {
                min_dist = d;
            }
            assert!(
                d > 0.65,
                "collision between {} and {} (dist = {:.3})",
                all_points[i].0,
                all_points[j].0,
                d
            );
        }
    }
    assert!(min_dist > 0.65);
}
