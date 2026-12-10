//! Authoritative 50% Wild PVP Interceptor, Map Conqueror One-Way Challenge Privilege,
//! and Live Turn-Based PVP Battle Orchestration (`BattleContext::PvpWild` with PVP artifact charge sync).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_core::{
    ArtifactInstance, ArtifactLoadout, BattleEngine, BattleInitState, BattleUnitInit, PetInstance,
    SkillBuild,
};
use game_data::GameData;
use rusqlite::params;
use shared_proto::{
    AgentEventKind, BattleContext, BattleSide, BattleSnapshot, CharSnapshot, GameErrorCode,
    ServerMsg, TurnCommand, UnitRef,
};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database, DbError};
use crate::net::session::SessionManager;
use crate::world::WorldManager;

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

struct ActiveBattle {
    engine: BattleEngine,
    /// `char_id -> UnitRef` for every human commander in this battle.
    participants: HashMap<u64, UnitRef>,
    /// Human `char_id`s who have already submitted their command for the current turn.
    submitted_this_turn: HashSet<u64>,
    /// Map `(UnitRef, artifact_slot) -> DB item_id` to persist PVP charge deductions accurately.
    artifact_db_ids: HashMap<(UnitRef, u8), u64>,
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

    /// Authoritatively validate & initiate a wild PVP battle (`BattleContext::PvpWild`) between
    /// `attacker_char_id` and `target_char_id` on their current shared PVP map.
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
        // 1. Atomic check + lock both participants in_battle inside WorldManager
        let (map_id, attacker_ent, target_ent, _meta) =
            world.try_lock_pvp_pair(attacker_char_id, target_char_id)?;

        // 2. Hydrate full combat snapshots from SQLite (gear, gems, potential, talents, 10 artifacts, 5 pets)
        let build_res = (|| -> Result<(BattleEngine, HashMap<(UnitRef, u8), u64>), DbError> {
            let att_snap =
                AuthCharService::build_char_snapshot_at_day(db, data, attacker_char_id, today)?;
            let tgt_snap =
                AuthCharService::build_char_snapshot_at_day(db, data, target_char_id, today)?;

            let mut artifact_db_ids = HashMap::new();
            let u_a = build_hero_unit_init(
                data,
                UnitRef {
                    side: BattleSide::TeamA,
                    slot: 0,
                },
                &att_snap,
                &mut artifact_db_ids,
            );
            let u_b = build_hero_unit_init(
                data,
                UnitRef {
                    side: BattleSide::TeamB,
                    slot: 0,
                },
                &tgt_snap,
                &mut artifact_db_ids,
            );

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
                vec![u_a, u_b],
            );
            let engine = BattleEngine::new(init, data)
                .map_err(|e| DbError::rejected(e.error_code(), e.to_string()))?;
            Ok((engine, artifact_db_ids))
        })();

        let (engine, artifact_db_ids) = match build_res {
            Ok(v) => v,
            Err(e) => {
                // Roll back in_battle lock cleanly on hydration error
                world.update_entity_flags(attacker_char_id, None, Some(false), None);
                world.update_entity_flags(target_char_id, None, Some(false), None);
                return Err(e.error_code());
            }
        };

        let battle_id = engine.battle_id();
        let snap = engine.snapshot();

        let mut participants = HashMap::new();
        participants.insert(
            attacker_char_id,
            UnitRef {
                side: BattleSide::TeamA,
                slot: 0,
            },
        );
        participants.insert(
            target_char_id,
            UnitRef {
                side: BattleSide::TeamB,
                slot: 0,
            },
        );

        self.battles.lock().unwrap().insert(
            battle_id,
            ActiveBattle {
                engine,
                participants,
                submitted_this_turn: HashSet::new(),
                artifact_db_ids,
            },
        );

        // Attach active battle snapshot for seamless disconnect-reconnect replay
        sessions.set_active_battle_by_char(attacker_char_id, Some(snap.clone()));
        sessions.set_active_battle_by_char(target_char_id, Some(snap.clone()));

        // Notify defender of incoming wild PVP battle + Ambush agent wakeup alert!
        world.send_to_char(target_char_id, ServerMsg::BattleStart(snap.clone()));
        world.send_to_char(
            target_char_id,
            ServerMsg::AgentAlert {
                kind: AgentEventKind::Ambush,
                summary: format!(
                    "在 {} 遭到「{}」发起野外 PVP 截杀！",
                    map_id, attacker_ent.name
                ),
                detail_json: format!(
                    r#"{{"battle_id":{},"map_id":"{}","attacker_char_id":{},"target_char_id":{}}}"#,
                    battle_id, map_id, attacker_char_id, target_ent.char_id
                ),
            },
        );

        // Audit log wild PVP initiation
        let _ = db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO audit_logs (action_type, actor_char_id, target_char_id, entity_id, detail_json, created_at)
                 VALUES ('wild_pvp_started', ?1, ?2, ?3, ?4, ?5)",
                params![
                    attacker_char_id as i64,
                    target_char_id as i64,
                    battle_id as i64,
                    format!(r#"{{"map_id":"{}"}}"#, map_id),
                    now_unix_ms()
                ],
            )?;
            Ok(())
        });

        Ok(snap)
    }

    /// Submit a participant's turn command (`char_cmd` + optional `pet_cmd`).
    /// When all alive human participants have submitted, resolves the turn deterministically,
    /// persists any PVP artifact charge deductions to SQLite, and broadcasts `TurnResolution`
    /// (+ `BattleEnd` if finished) to all participants.
    pub fn submit_turn_command(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        char_id: u64,
        battle_id: u64,
        turn: u16,
        char_cmd: TurnCommand,
        pet_cmd: Option<TurnCommand>,
    ) -> Result<(), GameErrorCode> {
        let mut broadcast_msgs: Vec<(u64, ServerMsg)> = Vec::new();
        let mut charge_updates: Vec<(u64, u16)> = Vec::new();
        let mut finished_participants: Vec<u64> = Vec::new();
        let mut updated_snap_for_sessions: Vec<(u64, Option<BattleSnapshot>)> = Vec::new();

        {
            let mut guard = self.battles.lock().unwrap();
            let Some(battle) = guard.get_mut(&battle_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            let Some(&hero_ref) = battle.participants.get(&char_id) else {
                return Err(GameErrorCode::BattleNotFound);
            };
            if battle.engine.turn() != turn {
                return Err(GameErrorCode::BadRequest);
            }

            battle
                .engine
                .submit_command(hero_ref, char_cmd)
                .map_err(|e| e.error_code())?;
            if let Some(pcmd) = pet_cmd {
                let pet_ref = UnitRef {
                    side: hero_ref.side,
                    slot: hero_ref.slot + 5,
                };
                if battle.engine.unit(pet_ref).is_some_and(|u| u.alive) {
                    battle
                        .engine
                        .submit_command(pet_ref, pcmd)
                        .map_err(|e| e.error_code())?;
                }
            }
            battle.submitted_this_turn.insert(char_id);

            // Check whether every alive human participant has submitted for this turn
            let all_humans_ready = battle.participants.iter().all(|(&cid, &uref)| {
                let alive = battle.engine.unit(uref).is_some_and(|u| u.alive);
                !alive || battle.submitted_this_turn.contains(&cid)
            });

            if all_humans_ready {
                let res = battle
                    .engine
                    .resolve_turn(data)
                    .map_err(|e| e.error_code())?;
                battle.submitted_this_turn.clear();

                // Sync PVP artifact charge reductions back to SQLite `character_artifacts`
                if battle.engine.context().is_pvp() {
                    for (&(uref, slot_idx), &item_id) in &battle.artifact_db_ids {
                        if let Some(u) = battle.engine.unit(uref) {
                            if let Some(art) = u.artifacts.get(slot_idx as usize) {
                                charge_updates.push((item_id, art.charges));
                            }
                        }
                    }
                }

                let participant_ids: Vec<u64> = battle.participants.keys().copied().collect();
                for &cid in &participant_ids {
                    broadcast_msgs.push((
                        cid,
                        ServerMsg::TurnResolution {
                            battle_id,
                            turn: res.turn,
                            events: res.events.clone(),
                            snapshot: res.snapshot.clone(),
                        },
                    ));
                }

                if res.finished {
                    for &cid in &participant_ids {
                        broadcast_msgs.push((
                            cid,
                            ServerMsg::BattleEnd {
                                battle_id,
                                winner: res.winner,
                                rewards_summary: vec!["野外 PVP 战斗结束".into()],
                            },
                        ));
                        updated_snap_for_sessions.push((cid, None));
                    }
                    finished_participants = participant_ids;
                    guard.remove(&battle_id);
                } else {
                    for &cid in &participant_ids {
                        updated_snap_for_sessions.push((cid, Some(res.snapshot.clone())));
                    }
                }
            }
        }

        // Persist updated PVP artifact charges outside battle lock
        if !charge_updates.is_empty() {
            let _ = db.with_immediate_tx(|tx| {
                let now = now_unix_ms();
                for (item_id, new_charges) in charge_updates {
                    tx.execute(
                        "UPDATE character_artifacts SET charges = ?1, updated_at = ?2 WHERE item_id = ?3",
                        params![new_charges as i64, now, item_id as i64],
                    )?;
                }
                Ok(())
            });
        }

        for (cid, snap_opt) in updated_snap_for_sessions {
            sessions.set_active_battle_by_char(cid, snap_opt);
        }
        for cid in finished_participants {
            world.update_entity_flags(cid, None, Some(false), None);
        }
        for (cid, msg) in broadcast_msgs {
            world.send_to_char(cid, msg);
        }

        Ok(())
    }
}

fn build_hero_unit_init(
    data: &GameData,
    unit_ref: UnitRef,
    snap: &CharSnapshot,
    artifact_db_ids: &mut HashMap<(UnitRef, u8), u64>,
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
            let slot = p.loadout_slot?;
            Some((
                slot,
                PetInstance {
                    pet_id: p.pet_id,
                    archetype_id: p.archetype_id.clone(),
                    name: p.name.clone(),
                    role: p.role,
                    grade: p.grade,
                    aptitude: p.aptitude,
                    traits: p.traits.clone(),
                    tradable: p.tradable,
                },
            ))
        })
        .collect();
    slotted_pets.sort_by_key(|(s, _)| *s);
    let pet_roster: Vec<PetInstance> = slotted_pets.into_iter().map(|(_, p)| p).collect();

    let mut init = BattleUnitInit::hero(
        unit_ref,
        snap.name.clone(),
        snap.class_id,
        snap.hero_asset_id.clone(),
        snap.stats,
    )
    .with_build(build)
    .with_artifacts(loadout)
    .with_pet_roster(pet_roster);
    init.initial_rage = 50;
    init
}
