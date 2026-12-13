//! Transitional shadow-table synchronization keeping legacy `characters` columns,
//! `inventory_stacks`, `character_materials`, and `character_pet_books` in 100% lockstep
//! with authoritative `character_inventory_stacks (container = 'bag')` balances.

use game_data::{EnlightenmentSchool, GameData, ItemDef, ItemDomainRef};

use crate::auth::gem_kind_to_str;
use crate::db::{grade_str, now_unix_ms, params, DbError, TursoTx};

fn school_key(s: EnlightenmentSchool) -> &'static str {
    match s {
        EnlightenmentSchool::Yanyang => "yanyang",
        EnlightenmentSchool::Youming => "youming",
        EnlightenmentSchool::Jifeng => "jifeng",
        EnlightenmentSchool::Qinglian => "qinglian",
    }
}

/// Synchronize legacy shadow tables/columns with authoritative `bag` totals for `def`.
pub(crate) fn sync_legacy_shadow_in_tx(
    tx: &TursoTx<'_>,
    data: &GameData,
    char_id: u64,
    def: &ItemDef,
) -> Result<(), DbError> {
    let bag_total: i64 = tx.query_row(
        "SELECT COALESCE(SUM(count), 0) FROM character_inventory_stacks
         WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2",
        params![char_id as i64, def.id.as_str()],
        |r| r.get(0),
    )?;
    let total = bag_total.max(0);
    let unbound_total: i64 = tx.query_row(
        "SELECT COALESCE(SUM(count), 0) FROM character_inventory_stacks
         WHERE owner_char_id = ?1 AND container = 'bag' AND item_def_id = ?2 AND bound = 0",
        params![char_id as i64, def.id.as_str()],
        |r| r.get(0),
    )?;
    let tradable = if unbound_total > 0 { 1i64 } else { 0i64 };

    match &def.domain_ref {
        ItemDomainRef::SalvageDust
        | ItemDomainRef::SpiritAnchorJade
        | ItemDomainRef::BurnRenewalElixir
        | ItemDomainRef::PetWashPill
        | ItemDomainRef::PetUpgradePill => {
            let col = match def.domain_ref {
                ItemDomainRef::SalvageDust => "salvage_dust",
                ItemDomainRef::SpiritAnchorJade => "spirit_anchor_jades",
                ItemDomainRef::BurnRenewalElixir => "burn_renewal_elixirs",
                ItemDomainRef::PetWashPill => "wash_pills",
                ItemDomainRef::PetUpgradePill => "pet_upgrade_pills",
                _ => unreachable!(),
            };
            tx.execute(
                &format!("UPDATE characters SET {col} = ?1, version = version + 1 WHERE char_id = ?2"),
                params![total, char_id as i64],
            )?;
        }
        ItemDomainRef::Gem { gem_kind, level } => {
            let key = gem_kind_to_str(*gem_kind);
            let gol = level.to_string();
            let tr = if *level >= data.gems.tradable_min_level && tradable == 1 { 1 } else { 0 };
            upsert_legacy_inventory_stack(tx, char_id, "gem", key, &gol, total, tr)?;
        }
        ItemDomainRef::EnlightenmentStone { school, grade } => {
            let key = school_key(*school);
            let gol = grade_str(*grade);
            let tr = if grade.is_tradable() && tradable == 1 { 1 } else { 0 };
            upsert_legacy_inventory_stack(tx, char_id, "enlightenment_stone", key, gol, total, tr)?;
        }
        ItemDomainRef::Medicine { medicine_id, .. } => {
            let grade = def.fixed_grade.unwrap_or(game_data::Grade::Ding);
            let gol = grade_str(grade);
            let tr = if grade.is_tradable() && tradable == 1 { 1 } else { 0 };
            upsert_legacy_inventory_stack(tx, char_id, "medicine", medicine_id, gol, total, tr)?;
        }
        ItemDomainRef::CraftingMaterial { material_id } => {
            if total == 0 {
                tx.execute(
                    "DELETE FROM character_materials WHERE owner_char_id = ?1 AND material_id = ?2",
                    params![char_id as i64, material_id.as_str()],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO character_materials (owner_char_id, material_id, count, updated_at)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(owner_char_id, material_id)
                     DO UPDATE SET count = excluded.count, updated_at = excluded.updated_at",
                    params![char_id as i64, material_id.as_str(), total, now_unix_ms()],
                )?;
            }
        }
        ItemDomainRef::PetSkillBook { skill_id } => {
            if total == 0 {
                tx.execute(
                    "DELETE FROM character_pet_books WHERE char_id = ?1 AND skill_id = ?2",
                    params![char_id as i64, skill_id.as_str()],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO character_pet_books (char_id, skill_id, count)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(char_id, skill_id) DO UPDATE SET count = excluded.count",
                    params![char_id as i64, skill_id.as_str(), total],
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn upsert_legacy_inventory_stack(
    tx: &TursoTx<'_>,
    char_id: u64,
    item_kind: &str,
    item_key: &str,
    grade_or_level: &str,
    total: i64,
    tradable: i64,
) -> Result<(), DbError> {
    if total == 0 {
        tx.execute(
            "DELETE FROM inventory_stacks
             WHERE owner_char_id = ?1 AND item_kind = ?2 AND item_key = ?3 AND grade_or_level = ?4",
            params![char_id as i64, item_kind, item_key, grade_or_level],
        )?;
    } else {
        tx.execute(
            "INSERT INTO inventory_stacks (owner_char_id, item_kind, item_key, grade_or_level, count, tradable)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(owner_char_id, item_kind, item_key, grade_or_level)
             DO UPDATE SET count = excluded.count, tradable = excluded.tradable",
            params![char_id as i64, item_kind, item_key, grade_or_level, total, tradable],
        )?;
    }
    Ok(())
}
