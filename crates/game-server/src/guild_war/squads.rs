//! Guild War squad assembly (`register_squad` & `register_party_squad`) and hero unit hydration.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use game_core::{ArtifactInstance, ArtifactLoadout, BattleUnitInit, PetInstance, SkillBuild};
use game_data::{FormationPos, GameData, PartyEffectKind};
use shared_proto::{CharSnapshot, GameErrorCode, GuildWarStage, UnitRef};

use crate::db::{Database, DbError};
use crate::guild::GuildManager;
use crate::party::PartyManager;

use super::{GuildWarManager, WarSquad};

impl GuildWarManager {
    /// Verifies every member belongs to `guild_id`, guild signed up for a PVP map, and zero duplicate
    /// assignment across squads.
    pub fn register_squad(
        &self,
        db: &Database,
        guild_id: u64,
        member_char_ids: Vec<u64>,
    ) -> Result<WarSquad, DbError> {
        if member_char_ids.is_empty() || member_char_ids.len() > 5 {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "帮战小队人数须在 1~5 人之间",
            ));
        }
        let unique: HashSet<u64> = member_char_ids.iter().copied().collect();
        if unique.len() != member_char_ids.len() {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "小队内不可包含重复成员",
            ));
        }

        // Verify all members belong to guild_id in SQLite
        for &cid in &member_char_ids {
            let (mgid, _) = GuildManager::get_member_guild_and_rank(db, cid)?;
            if mgid != guild_id {
                return Err(DbError::rejected(
                    GameErrorCode::GuildPermissionDenied,
                    format!("角色 {cid} 不属于帮派 {guild_id}"),
                ));
            }
        }

        let mut st = self.inner.lock().unwrap();
        if !matches!(
            st.stage,
            GuildWarStage::Preparation | GuildWarStage::ActiveBattle
        ) {
            return Err(DbError::rejected(
                GameErrorCode::GuildWarNotInStage,
                "仅备战期或开战期可组建帮战小队",
            ));
        }
        let Some(target_map_id) = st.signups.get(&guild_id).cloned() else {
            return Err(DbError::rejected(
                GameErrorCode::GuildWarNotInStage,
                "本帮尚未报名本期帮战",
            ));
        };
        // Reject member already assigned to another active squad
        for existing in st.squads.values() {
            if existing
                .member_char_ids
                .iter()
                .any(|cid| unique.contains(cid))
            {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "存在已在其他帮战小队中的成员",
                ));
            }
        }

        let squad_id = self.next_squad_id.fetch_add(1, Ordering::Relaxed);
        let squad = WarSquad {
            squad_id,
            guild_id,
            target_map_id,
            member_formations: (0..member_char_ids.len())
                .map(|i| (FormationPos::default_for_slot(i as u8), PartyEffectKind::Balanced))
                .collect(),
            member_char_ids,
            wins: 0,
            losses: 0,
        };
        st.squads.insert(squad_id, squad.clone());
        Ok(squad)
    }


    /// Register an active 1..=5 member same-guild party directly as a Guild War squad,
    /// preserving every `Following` member's custom `5×3` `FormationPos` and `PartyEffectKind`.
    pub fn register_party_squad(
        &self,
        db: &Database,
        parties: &PartyManager,
        guild_id: u64,
        leader_char_id: u64,
    ) -> Result<WarSquad, DbError> {
        if !parties.is_leader(leader_char_id) {
            return Err(DbError::rejected(
                GameErrorCode::NotPartyLeader,
                "仅队长可将当前队伍整队编入帮战小队",
            ));
        }
        let specs = parties
            .following_human_combatants_for(leader_char_id)
            .ok_or_else(|| DbError::rejected(GameErrorCode::NotInParty, "当前未加入任何队伍"))?;
        let member_char_ids: Vec<u64> = specs.iter().map(|s| s.char_id).collect();
        let member_formations: Vec<(FormationPos, PartyEffectKind)> = specs
            .iter()
            .map(|s| (s.formation_pos, s.effect))
            .collect();

        let mut squad = self.register_squad(db, guild_id, member_char_ids)?;
        squad.member_formations = member_formations.clone();
        let mut st = self.inner.lock().unwrap();
        if let Some(live) = st.squads.get_mut(&squad.squad_id) {
            live.member_formations = member_formations;
        }
        Ok(squad)
    }
}

pub(super) trait UnitRefExt {
    #[allow(clippy::wrong_self_convention)]
    fn is_pet_slot(self) -> bool;
}
impl UnitRefExt for UnitRef {
    fn is_pet_slot(self) -> bool {
        self.slot >= 5
    }
}

pub(super) fn build_war_hero_init(
    data: &GameData,
    unit_ref: UnitRef,
    snap: &CharSnapshot,
    artifact_db_ids: &mut HashMap<(UnitRef, u8), u64>,
    formation_pos: FormationPos,
    party_effect: PartyEffectKind,
) -> BattleUnitInit {
    let build = SkillBuild::validate_and_create(data, snap.class_id, &snap.talents)
        .unwrap_or_else(|_| SkillBuild::base_only(snap.class_id));
    let mut loadout = ArtifactLoadout::new();
    for a in &snap.artifacts {
        if let Some(slot_idx) = a.equipped_slot {
            if let Ok(inst) =
                ArtifactInstance::new(data, a.item_id, a.artifact_id.clone(), a.grade, a.charges)
            {
                if loadout.equip(data, inst, slot_idx as usize).is_ok() {
                    artifact_db_ids.insert((unit_ref, slot_idx), a.item_id);
                }
            }
        }
    }
    let mut slotted_pets: Vec<(u8, PetInstance)> = snap
        .pets
        .iter()
        .filter_map(|p| {
            let s = p.loadout_slot?;
            Some((s, PetInstance::from_snapshot(p)))
        })
        .collect();
    slotted_pets.sort_by_key(|(s, _)| *s);

    let mut init = BattleUnitInit::hero(
        unit_ref,
        snap.name.clone(),
        snap.class_id,
        snap.hero_asset_id.clone(),
        snap.stats,
    )
    .with_build(build)
    .with_artifacts(loadout)
    .with_slotted_pet_roster(slotted_pets)
    .with_formation(formation_pos, party_effect)
    .with_equipped_appearances(shared_proto::extract_equipped_appearances(&snap.equipment));
    init.initial_rage = 85;
    init
}
