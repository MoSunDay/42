//! Interactive turn-based PVE encounter launcher (`dao_sparring` / `star_mansion` / `tower_trial` / `hexagram_boss`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use game_core::{compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{BattleContext, BattleSide, BattleSnapshot, GameErrorCode, ServerMsg, UnitRef};

use crate::auth::AuthCharService;
use crate::db::{now_unix_ms, Database};
use crate::net::session::SessionManager;
use crate::party::{PartyCombatantSpec, PartyManager};
use crate::world::WorldManager;

use super::rewards::build_hero_unit_init;
use super::{ActiveBattle, PvpBattleManager};

impl PvpBattleManager {
    /// Launch a real-time interactive turn-based PVE battle (solo compatibility wrapper).
    #[allow(clippy::too_many_arguments)]
    pub fn start_interactive_pve(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        char_id: u64,
        encounter: &str,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        let empty = PartyManager::new();
        self.start_interactive_pve_with_party(db, data, world, sessions, &empty, char_id, encounter, today)
    }

    /// Launch a real-time interactive turn-based PVE battle carrying all `Following` party members
    /// with their custom `FormationPos` and `PartyEffectKind` selections into `TeamA`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_interactive_pve_with_party(
        &self,
        db: &Database,
        data: &GameData,
        world: &WorldManager,
        sessions: &SessionManager,
        parties: &PartyManager,
        char_id: u64,
        encounter: &str,
        today: i64,
    ) -> Result<BattleSnapshot, GameErrorCode> {
        if parties.is_active_follower(char_id) {
            return Err(GameErrorCode::NotPartyLeader);
        }
        let team_a_specs: Vec<PartyCombatantSpec> = parties
            .following_combatants_for(char_id)
            .unwrap_or_else(|| {
                vec![PartyCombatantSpec {
                    char_id,
                    formation_pos: FormationPos::default_for_slot(0),
                    effect: PartyEffectKind::Balanced,
                }]
            });
        for spec in &team_a_specs {
            if let Some((_, ent)) = world.get_entity(spec.char_id) {
                if ent.in_battle {
                    return Err(GameErrorCode::TargetBusyInBattle);
                }
            }
        }
        let encounter_key = match encounter {
            "star_mansion" | "star_mansions" => "star_mansion",
            "tower_trial" | "nine_heavens_tower" => "tower_trial",
            "hexagram_boss" | "hexagram_trials" => "hexagram_boss",
            _ => "dao_sparring",
        };

        let mut artifact_db_ids = HashMap::new();
        let mut participants = HashMap::new();
        let mut units = Vec::new();
        for (slot, spec) in team_a_specs.iter().enumerate() {
            let snap_char = AuthCharService::build_char_snapshot_at_day(db, data, spec.char_id, today)
                .map_err(|e| e.error_code())?;
            let uref = UnitRef {
                side: BattleSide::TeamA,
                slot: slot as u8,
            };
            let hero_u = build_hero_unit_init(data, uref, &snap_char, &mut artifact_db_ids)
                .with_formation(spec.formation_pos, spec.effect);
            units.push(hero_u);
            participants.insert(spec.char_id, uref);
        }
        let human_count = team_a_specs.len();

        // Helper to build scaled NPC cultivator / boss combatants
        let scale_stats = |mut s: shared_proto::CombatStats, hp_m: f32, atk_m: f32, def_m: f32, spd_m: f32| {
            s.hp = ((s.hp as f32) * hp_m).round().max(400.0) as u32;
            s.patk = ((s.patk as f32) * atk_m).round().max(120.0) as u32;
            s.matk = ((s.matk as f32) * atk_m).round().max(120.0) as u32;
            s.pdef = ((s.pdef as f32) * def_m).round().max(100.0) as u32;
            s.mdef = ((s.mdef as f32) * def_m).round().max(100.0) as u32;
            s.spd = ((s.spd as f32) * spd_m).round().max(120.0) as u32;
            s
        };

        let make_npc = |side: BattleSide,
                        slot: u8,
                        name: &str,
                        class_id: ClassId,
                        asset: &str,
                        hp_m: f32,
                        atk_m: f32,
                        def_m: f32,
                        spd_m: f32| {
            let base = compute_character_base_stats(data, class_id).unwrap();
            let mut u = BattleUnitInit::hero(
                UnitRef { side, slot },
                name,
                class_id,
                asset,
                scale_stats(base, hp_m, atk_m, def_m, spd_m),
            );
            u.initial_rage = 30;
            u
        };

        let make_pet_npc = |side: BattleSide, slot: u8, name: &str, asset: &str, hp_m: f32, atk_m: f32| {
            let base = compute_character_base_stats(data, ClassId::Tianjian).unwrap();
            BattleUnitInit::pet(
                UnitRef { side, slot },
                name,
                asset,
                scale_stats(base, hp_m, atk_m, 0.58, 0.90),
            )
        };

        match encounter_key {
            "star_mansion" => {
                // 3v3+pets Star Mansion tactical fight (only fill NPC allies for unoccupied TeamA slots)
                if human_count <= 1 {
                    units.push(make_npc(
                        BattleSide::TeamA,
                        1,
                        "济世护法",
                        ClassId::Jishi,
                        "hero_xuancaie",
                        0.95,
                        0.92,
                        0.92,
                        0.95,
                    ));
                }
                if human_count <= 2 {
                    units.push(make_npc(
                        BattleSide::TeamA,
                        2,
                        "灵虚师姐",
                        ClassId::Lingxu,
                        "hero_lingxugong",
                        0.90,
                        0.90,
                        0.88,
                        1.05,
                    ));
                }
                units.push(make_npc(
                    BattleSide::TeamB,
                    0,
                    "角木蛟星君",
                    ClassId::Xuanlei,
                    "boss_star_mansion",
                    1.15,
                    0.88,
                    0.84,
                    0.95,
                ));
                units.push(make_npc(
                    BattleSide::TeamB,
                    1,
                    "星宫剑卫",
                    ClassId::Tianjian,
                    "hero_jianxiake_xuanwu",
                    0.85,
                    0.82,
                    0.80,
                    0.90,
                ));
                units.push(make_npc(
                    BattleSide::TeamB,
                    2,
                    "星宫灵侍",
                    ClassId::Jishi,
                    "hero_xuancaie",
                    0.82,
                    0.78,
                    0.82,
                    0.85,
                ));
                units.push(make_pet_npc(
                    BattleSide::TeamB,
                    5,
                    "星宿灵狐",
                    "pet_linghu",
                    0.55,
                    0.68,
                ));
            }
            "tower_trial" => {
                // 2v3 Tower Guardian challenge
                if human_count <= 1 {
                    units.push(make_npc(
                        BattleSide::TeamA,
                        1,
                        "问道剑伴",
                        ClassId::Tianjian,
                        "hero_jianxiake",
                        0.95,
                        0.92,
                        0.90,
                        0.95,
                    ));
                }
                units.push(make_npc(
                    BattleSide::TeamB,
                    0,
                    "九重问道塔灵",
                    ClassId::Xuanlei,
                    "boss_five_peaks_demon",
                    1.12,
                    0.85,
                    0.82,
                    0.90,
                ));
                units.push(make_npc(
                    BattleSide::TeamB,
                    1,
                    "玄石傀儡·左",
                    ClassId::Tianjian,
                    "mob_rune_golem",
                    0.75,
                    0.75,
                    0.82,
                    0.78,
                ));
                units.push(make_npc(
                    BattleSide::TeamB,
                    2,
                    "玄石傀儡·右",
                    ClassId::Lingxu,
                    "mob_rune_golem",
                    0.72,
                    0.74,
                    0.80,
                    0.86,
                ));
            }
            "hexagram_boss" => {
                // 3v3+2pets Grand Hexagram Boss
                if human_count <= 1 {
                    units.push(make_npc(
                        BattleSide::TeamA,
                        1,
                        "仙盟长老·济世",
                        ClassId::Jishi,
                        "hero_xuancaie",
                        1.02,
                        0.96,
                        0.95,
                        0.96,
                    ));
                }
                if human_count <= 2 {
                    units.push(make_npc(
                        BattleSide::TeamA,
                        2,
                        "仙盟剑首·玄雷",
                        ClassId::Xuanlei,
                        "hero_longtaizi",
                        0.96,
                        0.98,
                        0.90,
                        0.94,
                    ));
                }
                units.push(make_npc(
                    BattleSide::TeamB,
                    0,
                    "乾天卦主",
                    ClassId::Xuanlei,
                    "boss_hexagram_sovereign",
                    1.32,
                    0.92,
                    0.88,
                    1.00,
                ));
                units.push(make_npc(
                    BattleSide::TeamB,
                    1,
                    "离火天兵",
                    ClassId::Tianjian,
                    "hero_jianxiake_xuanwu",
                    0.90,
                    0.86,
                    0.84,
                    0.92,
                ));
                units.push(make_npc(
                    BattleSide::TeamB,
                    2,
                    "坎水封师",
                    ClassId::Lingxu,
                    "hero_lingxugong",
                    0.86,
                    0.82,
                    0.82,
                    1.02,
                ));
                units.push(make_pet_npc(
                    BattleSide::TeamB,
                    5,
                    "灵渊小神龙",
                    "pet_xiaoshenlong",
                    0.62,
                    0.72,
                ));
            }
            _ => {
                // dao_sparring: crisp, super enjoyable 2v2+pets sparring
                if human_count <= 1 {
                    units.push(make_npc(
                        BattleSide::TeamA,
                        1,
                        "青云师妹",
                        ClassId::Jishi,
                        "hero_xuancaie",
                        0.92,
                        0.88,
                        0.88,
                        0.92,
                    ));
                }
                units.push(make_npc(
                    BattleSide::TeamB,
                    0,
                    "演武剑修",
                    ClassId::Tianjian,
                    "hero_jianxiake_xuanwu",
                    0.78,
                    0.72,
                    0.74,
                    0.88,
                ));
                units.push(make_npc(
                    BattleSide::TeamB,
                    1,
                    "演武雷使",
                    ClassId::Xuanlei,
                    "hero_longtaizi",
                    0.74,
                    0.72,
                    0.72,
                    0.84,
                ));
                units.push(make_pet_npc(
                    BattleSide::TeamB,
                    5,
                    "仙灵泡泡",
                    "pet_paopao",
                    0.46,
                    0.62,
                ));
            }
        }

        let battle_id = self.next_battle_id.fetch_add(1, Ordering::Relaxed);
        let seed = battle_id
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ char_id.wrapping_mul(0xBF58_476D)
            ^ (now_unix_ms() as u64);
        let init = BattleInitState::new(
            battle_id,
            BattleContext::PveActivity {
                activity_id: encounter_key.to_string(),
                stage: 1,
            },
            seed,
            units,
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
                pve_encounter: Some(encounter_key.to_string()),
                side_marks: HashMap::new(),
                side_deputies: HashMap::new(),
            },
        );

        for spec in &team_a_specs {
            world.update_entity_flags(spec.char_id, None, Some(true), None);
            sessions.set_active_battle_by_char(spec.char_id, Some(snap.clone()));
            if spec.char_id != char_id {
                world.send_to_char(spec.char_id, ServerMsg::BattleStart(snap.clone()));
            }
        }
        Ok(snap)
    }

}
