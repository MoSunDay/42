use game_core::{assemble_humanized_npc_unit, BattleEngine, BattleInitState};
use game_data::{ChallengeStar, FormationPos, GameData, Grade, PartyEffectKind};
use shared_proto::{BattleContext, BattleSide, UnitRef};

#[test]
fn humanized_npc_keeps_fixed_sect_appearance_and_pet_while_aligning_rating_to_player() {
    let data = GameData::load_embedded().unwrap();
    let npc = data.npc("npc_m02_qingqiu_envoy").unwrap();

    let low = assemble_humanized_npc_unit(
        &data,
        npc,
        UnitRef { side: BattleSide::TeamA, slot: 1 },
        ChallengeStar::Star1WuMinus,
        Some(FormationPos::new(1, 1)),
        PartyEffectKind::Balanced,
    )
    .unwrap();
    let high = assemble_humanized_npc_unit(
        &data,
        npc,
        UnitRef { side: BattleSide::TeamB, slot: 0 },
        ChallengeStar::Star7JiaPlus,
        Some(FormationPos::new(2, 1)),
        PartyEffectKind::Speed,
    )
    .unwrap();

    // Fixed sect, fixed appearance, fixed 6-slot gear IDs, fixed summon pet!
    assert_eq!(low.class_id, Some(npc.class_id));
    assert_eq!(high.class_id, Some(npc.class_id));
    assert_eq!(low.appearance, high.appearance);
    let low_ids: Vec<&str> = low.equipped_appearances.iter().map(|e| e.appearance_id.as_str()).collect();
    let high_ids: Vec<&str> = high.equipped_appearances.iter().map(|e| e.appearance_id.as_str()).collect();
    assert_eq!(low_ids, high_ids);
    assert_eq!(low_ids.len(), 6);
    assert_eq!(low.pet_roster.len(), 1);
    assert_eq!(high.pet_roster.len(), 1);
    assert_eq!(low.pet_roster[0].pet.archetype_id, npc.fixed_pet.archetype_id);
    assert_eq!(low.pet_roster[0].pet.name, npc.fixed_pet.pet_name);
    assert_eq!(high.pet_roster[0].pet.archetype_id, npc.fixed_pet.archetype_id);
    assert_eq!(high.pet_roster[0].pet.name, npc.fixed_pet.pet_name);

    // Concrete ratings & combat stats strictly scale with aligned TianGan tier!
    assert_eq!(low.equipped_appearances[0].grade, Grade::Wu);
    assert_eq!(high.equipped_appearances[0].grade, Grade::Jia);
    assert!(high.equipped_appearances[0].burn_active);
    assert!(high.stats.hp > low.stats.hp);
    assert!(high.pet_roster[0].pet.grade > low.pet_roster[0].pet.grade);

    // Launches real BattleEngine with both NPCs + their fixed summon pets deployed!
    let init = BattleInitState::new(
        777,
        BattleContext::PveActivity { activity_id: "npc_pk:test".into(), stage: 1 },
        42,
        vec![low, high],
    );
    let engine = BattleEngine::new(init, &data).expect("humanized NPC battle must initialize cleanly");
    let snap = engine.snapshot();
    // Both heroes + both fixed pets auto-deployed on slots 5..9
    assert_eq!(snap.units.len(), 4);
    assert!(snap.units.iter().any(|u| u.is_pet && u.name == npc.fixed_pet.pet_name));
}
