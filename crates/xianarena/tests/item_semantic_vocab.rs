//! Verification tests for `xianarena` unified canonical `ItemDefId` semantic vocabulary.

use game_data::{GameData, ItemCategory};
use xianarena::ml::{ItemSemanticVocab, ITEM_SEMANTIC_DIM};

#[test]
fn item_semantic_vocab_indexes_all_210_canonical_items_and_bridges_legacy_ids() {
    let data = GameData::load_embedded().expect("game-data");
    let vocab = ItemSemanticVocab::compile(&data);

    assert_eq!(vocab.len(), data.items.len());
    assert!(vocab.len() >= 210);

    // Every entry must have finite semantic features and valid category one-hot
    for e in &vocab.entries {
        assert_eq!(e.features.len(), ITEM_SEMANTIC_DIM);
        assert!(e.features.iter().all(|v| v.is_finite()));
        let cat_sum: f32 = e.features[0..10].iter().sum();
        assert!((cat_sum - 1.0).abs() < 1e-6, "invalid category one-hot on {}", e.item_def_id);
    }

    // Legacy English-tier medicine IDs bridge seamlessly onto canonical TianGan ItemDefIds
    assert_eq!(
        vocab.resolve_canonical_id("med_revive_s"),
        Some("med_revive_taichu_jia")
    );
    assert_eq!(
        vocab.resolve_canonical_id("med_cleanse_seal_a"),
        Some("med_cleanse_seal_tianxing_yi")
    );

    let rev = vocab.entry_for("med_revive_taichu_jia").unwrap();
    assert_eq!(rev.category_code, ItemCategory::Medicine.code());
    assert_eq!(rev.features[30], 1.0, "revive flag must be set on Taichu Revive Pill");

    let gem7 = vocab.entry_for("gem_chiyang_lv07").unwrap();
    assert_eq!(gem7.category_code, ItemCategory::Gem.code());
    assert_eq!(gem7.features[27], 1.0, "Lv7 gem must set potential activation feature");
    assert_eq!(gem7.features[17], 1.0, "Lv7 gem must be tradable");

    let jade = vocab.entry_for("treasure_taixu_spirit_anchor_jade").unwrap();
    assert_eq!(jade.category_code, ItemCategory::Treasure.code());
    assert_eq!(jade.features[31], 1.0, "Taixu Jade must set war-epoch renewal feature");
}
