//! Pet Progression Realm (`L01`) interactive hidden-encounter & hourly Bing+ guardian boss orchestration.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use game_ai::{build_pet_realm_guardian_squad_with_star, build_pet_realm_hourly_team_b, PetRealmGuardianFormation};
use game_core::{build_wild_pet_unit_init, BattleEngine, BattleInitState, BattleUnitInit, PetInstance};
use game_data::{ChallengeStar, DialogueChallengeKind, FormationPos, GameData, PartyEffectKind};
use shared_proto::{BattleContext, BattleSide, BattleSnapshot, ChallengeTierServerEvent, GameErrorCode, ServerMsg, UnitRef};
use xiantier::{error_code as tier_error_code, resolve_and_validate_star, score_character_loadout};

use crate::auth::AuthCharService;
use crate::db::Database;
use crate::net::session::SessionManager;
use crate::party::{PartyCombatantSpec, PartyManager};
use crate::pet_realm::hidden_encounter::build_hidden_encounter_team_b;
use crate::world::WorldManager;

use super::interactive_pve::build_battle_tier_assigned_event;
use super::rewards::build_hero_unit_init;
use super::{ActiveBattle, PvpBattleManager};

impl PvpBattleManager {
    /// Launch a solo or 1–5 `Following` party hidden walking encounter inside `L01`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_pet_realm_hidden_battle(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        parties: &PartyManager,
        sessions: &SessionManager,
        leader_char_id: u64,
        lure_active: bool,
        seed: u64,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        self.launch_pet_realm_battle_inner(
            db,
            data,
            world,
            parties,
            sessions,
            leader_char_id,
            seed,
            today,
            BattleContext::PetRealm {
                map_id: data.pet_realm.map_id.clone(),
                is_hourly_boss: false,
                spawn_id: None,
            },
            None,
            |party_size, battle_seed| {
                build_hidden_encounter_team_b(data, party_size, lure_active, battle_seed)
                    .map(|r| r.units)
            },
        )
        .map(|(snap, _)| snap)
    }

    /// Launch a solo or 1–5 `Following` party hourly visible Bing+ guardian boss battle inside `L01`.
    /// Delegates themed 4-formation elite guardian construction & elastic scaling to `game-ai`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_pet_realm_hourly_battle(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        parties: &PartyManager,
        sessions: &SessionManager,
        leader_char_id: u64,
        spawn_id: u64,
        boss_pet: PetInstance,
        seed: u64,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        let (snap, _) = self.start_pet_realm_hourly_battle_with_star(
            db, data, world, parties, sessions, leader_char_id, spawn_id, boss_pet, None, seed, today,
        )?;
        Ok(snap)
    }

    /// Launch an hourly visible Bing+ guardian boss battle parameterized by `ChallengeStar`.
    /// Strictly preserves the uniquely capturable `Bing+` wild summon in TeamB slot 5 while
    /// assembling the 4-hero guardian squad in slots `1..=4` via `crates/xiantier`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_pet_realm_hourly_battle_with_star(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        parties: &PartyManager,
        sessions: &SessionManager,
        leader_char_id: u64,
        spawn_id: u64,
        boss_pet: PetInstance,
        requested_star: Option<ChallengeStar>,
        seed: u64,
        today: i64,
    ) -> Result<(BattleSnapshot, Option<ChallengeTierServerEvent>), GameErrorCode> {
        let explicit_star = match requested_star {
            Some(s) => Some(
                resolve_and_validate_star(data, DialogueChallengeKind::PetRealmHourlyBoss, Some(s))
                    .map_err(|e| tier_error_code(&e))?,
            ),
            None => None,
        };
        let pet_clone = boss_pet;
        self.launch_pet_realm_battle_inner(
            db,
            data,
            world,
            parties,
            sessions,
            leader_char_id,
            seed,
            today,
            BattleContext::PetRealm {
                map_id: data.pet_realm.map_id.clone(),
                is_hourly_boss: true,
                spawn_id: Some(spawn_id),
            },
            explicit_star.map(|s| (DialogueChallengeKind::PetRealmHourlyBoss, s)),
            move |party_size, battle_seed| {
                let formation = PetRealmGuardianFormation::select_from_config(
                    data,
                    spawn_id ^ battle_seed,
                );
                if let Some(star) = explicit_star {
                    let mut units = build_pet_realm_guardian_squad_with_star(
                        data,
                        formation.id(),
                        star,
                        BattleSide::TeamB,
                        battle_seed,
                    );
                    let wild_slot = UnitRef { side: BattleSide::TeamB, slot: 5 };
                    let boss_unit = build_wild_pet_unit_init(data, wild_slot, pet_clone.clone(), true)
                        .map_err(|e| e.error_code())?;
                    units.push(boss_unit);
                    Ok(units)
                } else {
                    build_pet_realm_hourly_team_b(
                        data,
                        formation,
                        party_size,
                        pet_clone.clone(),
                        battle_seed,
                    )
                    .map(|spec| spec.units)
                    .map_err(|e| e.error_code())
                }
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn launch_pet_realm_battle_inner<F>(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        parties: &PartyManager,
        sessions: &SessionManager,
        leader_char_id: u64,
        seed: u64,
        today: i64,
        context: BattleContext,
        star_ctx: Option<(DialogueChallengeKind, ChallengeStar)>,
        build_team_b: F,
    ) -> Result<(BattleSnapshot, Option<ChallengeTierServerEvent>), GameErrorCode>
    where
        F: FnOnce(usize, u64) -> Result<Vec<BattleUnitInit>, GameErrorCode>,
    {
        if parties.is_active_follower(leader_char_id) {
            return Err(GameErrorCode::NotPartyLeader);
        }
        let team_a_specs: Vec<PartyCombatantSpec> = parties
            .following_combatants_for(leader_char_id)
            .unwrap_or_else(|| {
                vec![PartyCombatantSpec::human(leader_char_id, FormationPos::default_for_slot(0), PartyEffectKind::Balanced)]
            });
        for spec in &team_a_specs {
            if let Some((_, ent)) = world.get_entity(spec.char_id) {
                if ent.in_battle {
                    return Err(GameErrorCode::TargetBusyInBattle);
                }
            }
        }

        let mut artifact_db_ids = HashMap::new();
        let mut participants = HashMap::new();
        let mut units = Vec::new();
        let mut lead_snap = None;
        let mut npc_companion_ids = Vec::new();
        for (slot, spec) in team_a_specs.iter().enumerate() {
            if spec.npc_id.is_some() {
                continue;
            }
            let snap_char =
                AuthCharService::build_char_snapshot_at_day(db, data, spec.char_id, today)
                    .map_err(|e| e.error_code())?;
            if lead_snap.is_none() {
                lead_snap = Some(snap_char.clone());
            }
            let uref = UnitRef {
                side: BattleSide::TeamA,
                slot: slot as u8,
            };
            let hero_u = build_hero_unit_init(data, uref, &snap_char, &mut artifact_db_ids)
                .with_formation(spec.formation_pos, spec.effect);
            units.push(hero_u);
            participants.insert(spec.char_id, uref);
        }
        if let Some(lead_char) = lead_snap.as_ref() {
            let aligned_star = xianbond::align_npc_rating_to_player(data, lead_char).star;
            for (slot, spec) in team_a_specs.iter().enumerate() {
                if let Some(npc_id) = spec.npc_id.as_deref() {
                    if let Some(npc_spec) = data.npc(npc_id) {
                        let uref = UnitRef { side: BattleSide::TeamA, slot: slot as u8 };
                        let npc_u = game_core::assemble_humanized_npc_unit(
                            data,
                            npc_spec,
                            uref,
                            aligned_star,
                            Some(spec.formation_pos),
                            spec.effect,
                        )
                        .map_err(|e| e.error_code())?;
                        units.push(npc_u);
                        npc_companion_ids.push(npc_spec.id.clone());
                    }
                }
            }
        }

        let battle_id = self.next_battle_id.fetch_add(1, Ordering::Relaxed);
        let battle_seed = seed
            ^ battle_id.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ leader_char_id.wrapping_mul(0xBF58_476D);

        // Solo hourly boss challenge gets 4 random peer-level petless helpers (1 Healer + 1 Sealer + 3 DPS).
        if matches!(context, BattleContext::PetRealm { is_hourly_boss: true, .. })
            && team_a_specs.len() == 1
        {
            if let Some(lead_char) = lead_snap.as_ref() {
                let helpers = game_core::build_solo_matched_helpers(
                    data,
                    lead_char,
                    lead_char.stats,
                    battle_seed,
                )
                .map_err(|e| e.error_code())?;
                units.extend(helpers);
            }
        }

        let team_b = build_team_b(team_a_specs.len(), battle_seed)?;
        units.extend(team_b);

        let init = BattleInitState::new(battle_id, context, battle_seed, units);
        let engine = BattleEngine::new(init, data).map_err(|e| e.error_code())?;
        let snap = engine.snapshot();

        self.battles.lock().unwrap().insert(
            battle_id,
            ActiveBattle {
                engine,
                participants,
                submitted_this_turn: HashSet::new(),
                artifact_db_ids,
                pve_encounter: None,
                challenge_kind: star_ctx.map(|(k, _)| k),
                challenge_star: star_ctx.map(|(_, s)| s),
                quota_day: None,
                side_marks: HashMap::new(),
                side_deputies: HashMap::new(),
                pet_realm_telemetry: game_ai::PetRealmCaptureTelemetry::new(),
                pve_driver: None,
                npc_companion_ids,
                npc_pk_duel: None,
            },
        );

        let tier_ev = match (star_ctx, lead_snap.as_ref()) {
            (Some((k, s)), Some(lc)) => Some(build_battle_tier_assigned_event(
                data,
                battle_id,
                k,
                s,
                score_character_loadout(&lc.equipment, &lc.pets),
            )?),
            _ => None,
        };
        for spec in &team_a_specs {
            if spec.npc_id.is_some() { continue; }
            world.update_entity_flags(spec.char_id, None, Some(true), None);
            sessions.set_active_battle_by_char(spec.char_id, Some(snap.clone()));
            if spec.char_id != leader_char_id {
                world.send_to_char(spec.char_id, ServerMsg::BattleStart(snap.clone()));
                if let Some(ev) = &tier_ev {
                    world.send_to_char(spec.char_id, ServerMsg::ChallengeTier(ev.clone()));
                }
            }
        }
        Ok((snap, tier_ev))
    }
}
