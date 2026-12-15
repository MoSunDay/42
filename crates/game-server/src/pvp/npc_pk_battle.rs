//! Live interactive 1v1(+pets) PK duel triggered by humanized NPC dialogue random events.
//!
//! Spawns Player (+ active summon pet) on TeamA vs Humanized NPC (+ fixed summon pet, fixed sect,
//! fixed 6-slot appearance, concrete TianGan rating aligned to the player) on TeamB.
//! Zero durability / artifact charge / daily-quota loss; settles affinity & rewards on completion.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use game_core::{assemble_humanized_npc_unit, BattleEngine, BattleInitState};
use game_data::{FormationPos, GameData, PartyEffectKind};
use shared_proto::{BattleContext, BattleSide, BattleSnapshot, GameErrorCode, UnitRef};
use xianbond::align_npc_rating_to_player;

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database};
use crate::net::session::SessionManager;
use crate::world::WorldManager;

use super::rewards::build_hero_unit_init;
use super::{ActiveBattle, NpcPkBattleMeta, PvpBattleManager};

impl PvpBattleManager {
    #[allow(clippy::too_many_arguments)]
    pub fn start_npc_pk_duel(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        char_id: u64,
        npc_id: &str,
        event_id: u64,
        reset_day: i64,
        reward_silver: u64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        let npc = data.npc(npc_id).ok_or(GameErrorCode::InvalidTarget)?;
        if let Some((_, ent)) = world.get_entity(char_id) {
            if ent.in_battle {
                return Err(GameErrorCode::TargetBusyInBattle);
            }
        }
        let player_snap = AuthCharService::build_char_snapshot_at_day(db, data, char_id, reset_day)
            .map_err(|e| e.error_code())?;
        let aligned = align_npc_rating_to_player(data, &player_snap);

        let mut artifact_db_ids = HashMap::new();
        let mut participants = HashMap::new();
        let player_ref = UnitRef { side: BattleSide::TeamA, slot: 0 };
        let player_u = build_hero_unit_init(data, player_ref, &player_snap, &mut artifact_db_ids)
            .with_formation(FormationPos::default_for_slot(0), PartyEffectKind::Balanced);
        participants.insert(char_id, player_ref);

        let npc_ref = UnitRef { side: BattleSide::TeamB, slot: 0 };
        let npc_u = assemble_humanized_npc_unit(
            data,
            npc,
            npc_ref,
            aligned.star,
            Some(FormationPos::default_for_slot(0)),
            PartyEffectKind::Balanced,
        )
        .map_err(|e| e.error_code())?;

        let battle_id = self.next_battle_id.fetch_add(1, Ordering::Relaxed);
        let seed = battle_id
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ char_id.wrapping_mul(0xBF58_476D)
            ^ npc.fixed_pet.signature_seed
            ^ (now_unix_ms() as u64);

        let init = BattleInitState::new(
            battle_id,
            BattleContext::PveActivity {
                activity_id: format!("npc_pk:{}", npc.id),
                stage: 1,
            },
            seed,
            vec![player_u, npc_u],
        );
        let engine = BattleEngine::new(init, data).map_err(|e| e.error_code())?;
        let snap = engine.snapshot();

        self.battles.lock().unwrap().insert(
            battle_id,
            ActiveBattle {
                engine,
                participants,
                submitted_this_turn: HashSet::new(),
                artifact_db_ids,
                pve_encounter: Some(format!("npc_pk:{}", npc.id)),
                pve_driver: None,
                challenge_kind: None,
                challenge_star: Some(aligned.star),
                quota_day: Some(reset_day),
                side_marks: HashMap::new(),
                side_deputies: HashMap::new(),
                pet_realm_telemetry: game_ai::PetRealmCaptureTelemetry::new(),
                npc_companion_ids: vec![],
                npc_pk_duel: Some(NpcPkBattleMeta {
                    char_id,
                    npc_id: npc.id.clone(),
                    event_id,
                    reset_day,
                    reward_silver,
                }),
            },
        );

        world.update_entity_flags(char_id, None, Some(true), None);
        sessions.set_active_battle_by_char(char_id, Some(snap.clone()));
        Ok(snap)
    }
}
