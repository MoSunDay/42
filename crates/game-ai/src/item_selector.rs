//! Pure-functional `ItemDefId` & `ItemSubCategory` battle-item selector for `game-ai`.
//!
//! Eliminates legacy hardcoded English-tier medicine IDs (`med_heal_a`, `med_revive_s`, ...)
//! by resolving combat consumables dynamically through `GameData::items` (`ItemCatalog`).

use game_data::{GameData, Grade, ItemDef, ItemDomainRef, ItemSubCategory};

/// Select the highest-grade canonical [`ItemDef`] & its combat engine `medicine_id` for a given
/// [`ItemSubCategory`] and `revive_required` predicate.
pub fn select_medicine_item(
    data: &GameData,
    sub: ItemSubCategory,
    revive_required: bool,
) -> Option<(&ItemDef, &str)> {
    data.items
        .by_sub_category(sub)
        .into_iter()
        .filter_map(|def| {
            let ItemDomainRef::Medicine { medicine_id, .. } = &def.domain_ref else {
                return None;
            };
            let spec = data.medicine(medicine_id)?;
            if spec.can_revive != revive_required {
                return None;
            }
            let grade_rank = def.fixed_grade.unwrap_or(Grade::Wu);
            Some((grade_rank, spec.base_value, def, medicine_id.as_str()))
        })
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
        .map(|(_, _, def, med_id)| (def, med_id))
}

/// Select the combat-engine `medicine_id` string dynamically via `ItemCatalog` & `ItemSubCategory`.
pub fn select_battle_medicine_id(
    data: &GameData,
    sub: ItemSubCategory,
    revive_required: bool,
) -> Option<String> {
    select_medicine_item(data, sub, revive_required).map(|(_, med_id)| med_id.to_string())
}

/// Resolve any combat `medicine_id` or canonical `ItemDefId` to its canonical [`ItemDef`].
pub fn canonical_medicine_item<'a>(data: &'a GameData, id: &str) -> Option<&'a ItemDef> {
    if let Some(def) = data.items.resolve(id) {
        if matches!(def.domain_ref, ItemDomainRef::Medicine { .. }) {
            return Some(def);
        }
    }
    data.items.for_medicine(id)
}

/// Pure predicate: true if `id` (either canonical `ItemDefId` or runtime `medicine_id`) can revive.
pub fn is_revive_medicine(data: &GameData, id: &str) -> bool {
    data.medicine(id).is_some_and(|m| m.can_revive)
}

/// Pure predicate: true if `id` belongs to a seal/debuff cleansing medicine subcategory.
pub fn is_cleanse_medicine(data: &GameData, id: &str) -> bool {
    canonical_medicine_item(data, id).is_some_and(|def| {
        matches!(
            def.sub_category,
            ItemSubCategory::CleanseSeal | ItemSubCategory::CleanseDebuff
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_all_five_combat_medicine_roles_by_canonical_item_def_id() {
        let data = GameData::load_embedded().expect("game-data");

        let (rev_def, rev_id) = select_medicine_item(&data, ItemSubCategory::HealHp, true).unwrap();
        assert_eq!(rev_def.id.as_str(), "med_revive_taichu_jia");
        assert!(is_revive_medicine(&data, rev_def.id.as_str()));
        assert!(is_revive_medicine(&data, rev_id));

        let (heal_def, _) = select_medicine_item(&data, ItemSubCategory::HealHp, false).unwrap();
        assert_eq!(heal_def.id.as_str(), "med_heal_chizhi_yi");

        let (mp_def, _) = select_medicine_item(&data, ItemSubCategory::RestoreMp, false).unwrap();
        assert_eq!(mp_def.id.as_str(), "med_mp_biluo_yi");

        let (seal_def, seal_id) =
            select_medicine_item(&data, ItemSubCategory::CleanseSeal, false).unwrap();
        assert_eq!(seal_def.id.as_str(), "med_cleanse_seal_tianxing_yi");
        assert!(is_cleanse_medicine(&data, seal_id));

        let (debuff_def, debuff_id) =
            select_medicine_item(&data, ItemSubCategory::CleanseDebuff, false).unwrap();
        assert_eq!(debuff_def.id.as_str(), "med_cleanse_debuff_chengyuan_yi");
        assert!(is_cleanse_medicine(&data, debuff_id));
    }
}
