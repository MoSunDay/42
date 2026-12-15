//! Authoritative 50% Wild PVP Interceptor, Map Conqueror One-Way Challenge Privilege,
//! and Live Turn-Based PVP/PVE Battle Orchestration.

mod command_marks;
mod interactive_pve;
mod npc_pk_battle;
mod pet_realm_battle;
mod pve_mechanics;
pub(crate) mod rewards;
mod turn_submit;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_core::{BattleEngine, BattleInitState};
use game_data::{ChallengeStar, DialogueChallengeKind, FormationPos, GameData, PartyEffectKind};
use crate::db::params;
use shared_proto::{
    AgentEventKind, BattleCommandMarkEntry, BattleContext, BattleSide, BattleSnapshot,
    GameErrorCode, ServerMsg, UnitRef,
};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database, DbError};
use crate::net::session::SessionManager;
use crate::party::{PartyCombatantSpec, PartyManager};
use crate::world::WorldManager;
pub use pve_mechanics::InteractivePveOpts;
use rewards::build_hero_unit_init;

/// Canonical Wild PVP & Map Conqueror One-Way Privilege decision matrix.
///
/// Enforces:
/// 1. `is_pvp_map == false` (5 safe maps `M01`–`M05`) -> `Err(SafeZoneNoPvp)`.
/// 2. `attacker_guild_id.is_some() && attacker_guild_id == target_guild_id` -> `Err(SameGuildProtected)`.
/// 3. Conquered PVP map (`map_owner_guild_id == Some(owner)`):
///    - Non-owner challenging owner (`target_guild_id == Some(owner) && attacker_guild_id != Some(owner)`)
///      -> **STRICTLY REJECTED** `Err(TargetIsMapOwnerProtected)`!
///    - Owner challenging non-owner -> **ALLOWED** (one-way territory sweep privilege).
///    - Non-owner vs different non-owner (or guildless) -> **ALLOWED** (open PVP rivalry).
/// 4. Unclaimed PVP map (`map_owner_guild_id == None`) -> **ALLOWED** (except same guild).
pub fn evaluate_wild_pvp_challenge(
    is_pvp_map: bool,
    map_owner_guild_id: Option<u64>,
    attacker_guild_id: Option<u64>,
    target_guild_id: Option<u64>,
) -> Result<(), GameErrorCode> {
    if !is_pvp_map {
        return Err(GameErrorCode::SafeZoneNoPvp);
    }
    if attacker_guild_id.is_some() && attacker_guild_id == target_guild_id {
        return Err(GameErrorCode::SameGuildProtected);
    }
    if let Some(owner_gid) = map_owner_guild_id {
        if target_guild_id == Some(owner_gid) && attacker_guild_id != Some(owner_gid) {
            return Err(GameErrorCode::TargetIsMapOwnerProtected);
        }
    }
    Ok(())
}

/// Canonical party-aware Wild PVP & Territory Conqueror One-Way Challenge Redline evaluator.
///
/// Closes every possible team-based bypass loophole:
/// 1. Safe maps (`M01`–`M05`) -> `Err(SafeZoneNoPvp)`.
/// 2. Any attacker member sharing a guild with any defender member -> `Err(SameGuildProtected)`.
/// 3. Conquered PVP map (`map_owner_guild_id == Some(owner)`):
///    - If ANY defender belongs to `owner` AND attackers are NOT 100% members of `owner`
///      -> **STRICTLY REJECTED** `Err(TargetIsMapOwnerProtected)` (prevents guildless-leader or
///      mixed-guild squads from bypassing territory protection!).
///    - Pure `owner` squad challenging non-owner defenders -> **ALLOWED** (one-way territory sweep).
pub fn evaluate_wild_pvp_party_challenge(
    is_pvp_map: bool,
    map_owner_guild_id: Option<u64>,
    attacker_guild_ids: &[Option<u64>],
    target_guild_ids: &[Option<u64>],
) -> Result<(), GameErrorCode> {
    if !is_pvp_map {
        return Err(GameErrorCode::SafeZoneNoPvp);
    }
    if attacker_guild_ids.is_empty() || target_guild_ids.is_empty() {
        return Err(GameErrorCode::InvalidTarget);
    }
    for &ag in attacker_guild_ids {
        if ag.is_some() && target_guild_ids.contains(&ag) {
            return Err(GameErrorCode::SameGuildProtected);
        }
    }
    if let Some(owner_gid) = map_owner_guild_id {
        let target_has_owner = target_guild_ids.contains(&Some(owner_gid));
        let attacker_all_owner = attacker_guild_ids.iter().all(|&g| g == Some(owner_gid));
        if target_has_owner && !attacker_all_owner {
            return Err(GameErrorCode::TargetIsMapOwnerProtected);
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub(crate) struct NpcPkBattleMeta {
    pub char_id: u64,
    pub npc_id: String,
    pub event_id: u64,
    pub reset_day: i64,
    pub reward_silver: u64,
}

struct ActiveBattle {
    engine: BattleEngine,
    /// `char_id -> UnitRef` for every human commander in this battle.
    participants: HashMap<u64, UnitRef>,
    /// Human `char_id`s who have already submitted their command for the current turn.
    submitted_this_turn: HashSet<u64>,
    /// Map `(UnitRef, artifact_slot) -> DB item_id` to persist PVP charge deductions accurately.
    artifact_db_ids: HashMap<(UnitRef, u8), u64>,
    /// Optional interactive PVE encounter tag (`dao_sparring` | `star_mansion` | `tower_trial` | `hexagram_boss`).
    pve_encounter: Option<String>,
    /// Optional XianTier dialogue challenge kind & selected star for tiered settlement.
    challenge_kind: Option<DialogueChallengeKind>,
    challenge_star: Option<ChallengeStar>,
    /// Logical server reset day locked when an interactive PVE battle begins (for daily quota ledger).
    quota_day: Option<i64>,
    /// Team-private tactical command marks isolated strictly by `BattleSide`.
    side_marks: HashMap<BattleSide, HashMap<UnitRef, BattleCommandMarkEntry>>,
    /// Side-authorized deputy commanders granted by the side leader.
    side_deputies: HashMap<BattleSide, HashSet<u64>>,
    /// Public-event-only capture telemetry for fair L01 hourly guardian AI.
    pet_realm_telemetry: game_ai::PetRealmCaptureTelemetry,
    pve_driver: Option<pve_mechanics::PveAiDriver>,
    npc_companion_ids: Vec<String>,
    npc_pk_duel: Option<NpcPkBattleMeta>,
}

/// Thread-safe live battle coordinator handling wild PVP launches & turn resolution.
pub struct PvpBattleManager {
    next_battle_id: AtomicU64,
    battles: Mutex<HashMap<u64, ActiveBattle>>,
}

impl Default for PvpBattleManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PvpBattleManager {
    pub fn new() -> Self {
        Self {
            next_battle_id: AtomicU64::new(10_000),
            battles: Mutex::new(HashMap::new()),
        }
    }

    pub fn active_battle_count(&self) -> usize {
        self.battles.lock().unwrap().len()
    }

    /// Authoritatively validate & initiate a solo wild PVP battle (`BattleContext::PvpWild`).
    #[allow(clippy::too_many_arguments)]
    pub fn initiate_wild_pvp(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        attacker_char_id: u64,
        target_char_id: u64,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        let empty = PartyManager::new();
        self.initiate_wild_pvp_with_parties(
            db,
            data,
            world,
            sessions,
            &empty,
            attacker_char_id,
            target_char_id,
            today,
        )
    }

    /// Authoritatively validate & initiate a solo or 5v5/10v10 party Wild PVP battle
    /// (`BattleContext::PvpWild`) carrying all `Following` party members with their free
    /// `FormationPos` and 5-effect `PartyEffectKind` selections!
    #[allow(clippy::too_many_arguments)]
    pub fn initiate_wild_pvp_with_parties(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        parties: &PartyManager,
        attacker_char_id: u64,
        target_char_id: u64,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        if attacker_char_id == target_char_id {
            return Err(GameErrorCode::InvalidTarget);
        }
        // Only the party leader may initiate party PVP when actively following
        if parties.is_active_follower(attacker_char_id) {
            return Err(GameErrorCode::NotPartyLeader);
        }

        let team_a_specs: Vec<PartyCombatantSpec> = parties
            .following_human_combatants_for(attacker_char_id)
            .unwrap_or_else(|| {
                vec![PartyCombatantSpec {
                    char_id: attacker_char_id,
                    npc_id: None,
                    formation_pos: FormationPos::default_for_slot(0),
                    effect: PartyEffectKind::Balanced,
                }]
            });
        let team_b_specs: Vec<PartyCombatantSpec> = parties
            .following_human_combatants_for(target_char_id)
            .unwrap_or_else(|| {
                vec![PartyCombatantSpec {
                    char_id: target_char_id,
                    npc_id: None,
                    formation_pos: FormationPos::default_for_slot(0),
                    effect: PartyEffectKind::Balanced,
                }]
            });

        let a_ids: Vec<u64> = team_a_specs.iter().map(|s| s.char_id).collect();
        let b_ids: Vec<u64> = team_b_specs.iter().map(|s| s.char_id).collect();

        // 1. Atomic party-wide check (same map, !in_battle, 50% PVP, no same-guild, one-way territory redline)
        let (map_id, att_ents, _tgt_ents, _meta) =
            world.try_lock_pvp_parties(&a_ids, &b_ids)?;
        let attacker_name = att_ents
            .first()
            .map(|e| e.name.clone())
            .unwrap_or_else(|| format!("修士#{attacker_char_id}"));

        // 2. Hydrate full combat snapshots for all 1..=5 members on both sides with custom formations & 5 effects
        #[allow(clippy::type_complexity)]
        let build_res = (|| -> Result<(BattleEngine, HashMap<(UnitRef, u8), u64>, HashMap<u64, UnitRef>), DbError> {
            let mut artifact_db_ids = HashMap::new();
            let mut participants = HashMap::new();
            let mut units = Vec::with_capacity(team_a_specs.len() + team_b_specs.len());

            for (slot, spec) in team_a_specs.iter().enumerate() {
                let snap = AuthCharService::build_char_snapshot_at_day(db, data, spec.char_id, today)?;
                let uref = UnitRef {
                    side: BattleSide::TeamA,
                    slot: slot as u8,
                };
                let unit = build_hero_unit_init(data, uref, &snap, &mut artifact_db_ids)
                    .with_formation(spec.formation_pos, spec.effect);
                units.push(unit);
                participants.insert(spec.char_id, uref);
            }
            for (slot, spec) in team_b_specs.iter().enumerate() {
                let snap = AuthCharService::build_char_snapshot_at_day(db, data, spec.char_id, today)?;
                let uref = UnitRef {
                    side: BattleSide::TeamB,
                    slot: slot as u8,
                };
                let unit = build_hero_unit_init(data, uref, &snap, &mut artifact_db_ids)
                    .with_formation(spec.formation_pos, spec.effect);
                units.push(unit);
                participants.insert(spec.char_id, uref);
            }

            let battle_id = self.next_battle_id.fetch_add(1, Ordering::Relaxed);
            let seed = battle_id
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ attacker_char_id.wrapping_mul(0xBF58_476D)
                ^ target_char_id.wrapping_mul(0x94D0_49BB);
            let init = BattleInitState::new(
                battle_id,
                BattleContext::PvpWild {
                    map_id: map_id.clone(),
                },
                seed,
                units,
            );
            let engine = BattleEngine::new(init, data)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            Ok((engine, artifact_db_ids, participants))
        })();

        let (engine, artifact_db_ids, participants) = match build_res {
            Ok(v) => v,
            Err(e) => {
                // Roll back in_battle locks cleanly for every combatant on hydration error
                for &cid in a_ids.iter().chain(b_ids.iter()) {
                    world.update_entity_flags(cid, None, Some(false), None);
                }
                return Err(e.error_code());
            }
        };

        let battle_id = engine.battle_id();
        let snap = engine.snapshot();

        self.battles.lock().unwrap().insert(
            battle_id,
            ActiveBattle {
                engine,
                participants,
                submitted_this_turn: HashSet::new(),
                artifact_db_ids,
                pve_encounter: None,
                challenge_kind: None,
                challenge_star: None,
                quota_day: None,
                side_marks: HashMap::new(),
                side_deputies: HashMap::new(),
                pet_realm_telemetry: game_ai::PetRealmCaptureTelemetry::new(),
                pve_driver: None,
                npc_companion_ids: vec![],
                npc_pk_duel: None,
            },
        );

        // Attach active battle snapshot for seamless disconnect-reconnect replay on all participants
        for &cid in a_ids.iter().chain(b_ids.iter()) {
            sessions.set_active_battle_by_char(cid, Some(snap.clone()));
        }

        // Notify non-caller TeamA teammates & all TeamB defenders of BattleStart + Ambush alert!
        for &cid in &a_ids {
            if cid != attacker_char_id {
                world.send_to_char(cid, ServerMsg::BattleStart(snap.clone()));
            }
        }
        for &cid in &b_ids {
            world.send_to_char(cid, ServerMsg::BattleStart(snap.clone()));
            world.send_to_char(
                cid,
                ServerMsg::AgentAlert {
                    kind: AgentEventKind::Ambush,
                    summary: format!(
                        "在 {} 遭到「{}」队伍发起野外 PVP 截杀！",
                        map_id, attacker_name
                    ),
                    detail_json: format!(
                        r#"{{"battle_id":{},"map_id":"{}","attacker_char_id":{},"target_char_id":{},"team_a_size":{},"team_b_size":{}}}"#,
                        battle_id, map_id, attacker_char_id, cid, a_ids.len(), b_ids.len()
                    ),
                },
            );
        }

        // Audit log wild PVP initiation
        let _ = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
                 VALUES ('wild_pvp_started', ?1, ?2, ?3, ?4, ?5)",
                params![
                    attacker_char_id as i64,
                    target_char_id as i64,
                    battle_id as i64,
                    format!(r#"{{"map_id":"{}","team_a":{},"team_b":{}}}"#, map_id, a_ids.len(), b_ids.len()),
                    now_unix_ms()
                ],
            )?;
            Ok(())
        });

        Ok(snap)
    }

}
