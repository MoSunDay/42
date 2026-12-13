use game_core::{
    generate_pet, release_pet_for_pills, wash_pet_aptitude, DeterministicRng, GradeWeights,
    PetLoadout,
};
use game_data::{GameData, Grade};
use shared_proto::GameErrorCode;

#[test]
fn five_pet_loadout_dedup_bounds_and_a_plus_tradable_redline() {
    let data = GameData::load_embedded().unwrap();
    let mut rng = DeterministicRng::new(1010);

    let archetypes = [
        ("pet_yunling", Grade::Yi),
        ("pet_xuanjia_turtle", Grade::Bing),
        ("pet_jiuwei_fox", Grade::Jia),
        ("pet_cangyuan_chi", Grade::Ding),
        ("pet_moyu_golem", Grade::Yi),
    ];

    let mut roster = Vec::new();
    let mut loadout = PetLoadout::new();
    for idx in 0..game_core::MAX_PET_LOADOUT_SLOTS {
        let (arch, grade) = archetypes[idx % archetypes.len()];
        let pet = generate_pet(&data, (idx + 1) as u64, arch, grade, &mut rng).unwrap();
        assert_eq!(pet.traits.len(), 3);
        if grade >= Grade::Bing {
            assert!(pet.assert_tradable().is_ok());
        } else {
            assert_eq!(
                pet.assert_tradable().unwrap_err().error_code(),
                GameErrorCode::GradeBelowATradeForbidden
            );
        }
        roster.push(pet);
        loadout.assign_slot(&roster, (idx + 1) as u64, idx as u8).unwrap();
    }

    assert_eq!(loadout.active_count(), 20);
    assert_eq!(loadout.starter_pet_id(), Some(1));
    assert_eq!(loadout.slots[19], Some(20));

    // Slot 20 (21st carried pet) must be rejected!
    assert_eq!(
        loadout.assign_slot(&roster, 1, 20).unwrap_err().error_code(),
        GameErrorCode::PetLoadoutLimitReached
    );

    // Moving pet #1 to slot 3 cleanly vacates slot 0 without duplicating pet_id
    loadout.assign_slot(&roster, 1, 3).unwrap();
    assert_eq!(loadout.slots[0], None);
    assert_eq!(loadout.slots[3], Some(1));
    assert_eq!(loadout.active_count(), 19);

    // Releasing B-grade pet #2 reclaims 3 wash pills and vacates slot 1
    let mut pills = 0u32;
    let gained = release_pet_for_pills(&mut roster, &mut loadout, 2, &mut pills).unwrap();
    assert_eq!(gained, 3);
    assert_eq!(pills, 3);
    assert_eq!(loadout.slot_of(2), None);

    // Washing pet #4 updates grade, aptitude, and tradability flag atomically
    let weights = GradeWeights { wu: 0, ding: 0, bing: 0, yi: 50, jia: 50 };
    let pet4 = roster.iter_mut().find(|p| p.pet_id == 4).unwrap();
    let (new_g, new_apt) = wash_pet_aptitude(&data, pet4, &mut pills, weights, &mut rng).unwrap();
    assert!(new_g >= Grade::Yi);
    assert!(new_apt >= 102);
    assert!(pet4.tradable);
    assert_eq!(pills, 2);
}
