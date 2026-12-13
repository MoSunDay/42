//! Fair-play `PartialBattleView` -> `TurnInputs` feature bridge & Tier-2 Fog-of-War
//! `BattleEvent` -> Delta-Rule fast-weight memory encoder.
//!
//! Strictly observes only public battlefield state and own team roster (zero peeking into
//! opponent commands), mapping legal `TurnCommand`s onto the active `KbWeights` card catalog.

use std::collections::{HashMap, HashSet};

use game_core::battle::{is_any_sealed, opposite_side, BattleUnit};
use shared_proto::{BattleEvent, BattleSide, TurnCommand, UnitRef};

use crate::dynareason::codec::SYM_DIM;
use crate::dynareason::hash::{pool_sym_vec, sym_vec};
use crate::dynareason::forward::{EpisodeFastWeights, TurnInputs};
use crate::dynareason::weights::KbWeights;
use crate::policy::PartialBattleView;

/// Extracted turn bundle linking DynaReason tensor indices back to authoritative `TurnCommand`s.
pub struct ExtractedViewTurn {
    pub inputs: TurnInputs,
    pub actors: Vec<UnitRef>,
    pub unit_commands: Vec<Vec<TurnCommand>>,
}

fn class_id_str(u: &BattleUnit) -> String {
    if let Some(cid) = u.class_id {
        format!("{cid:?}").to_lowercase()
    } else if let Some(arch) = &u.pet_archetype_id {
        arch.to_lowercase()
    } else {
        "unit".to_string()
    }
}

fn collect_unit_tags(u: &BattleUnit, kb: &KbWeights, rel_tags: &HashSet<&str>) -> Vec<String> {
    let mut tags = Vec::with_capacity(4);
    if u.is_stealthed() {
        tags.push("stealth".to_string());
    }
    if u.shield > 0 {
        tags.push("shielded".to_string());
    }
    for st in &u.statuses {
        let k = st.key.to_lowercase();
        if k.contains("phys_immune") && !tags.iter().any(|t| t == "phys_immune") {
            tags.push("phys_immune".to_string());
        }
        if k.contains("stealth") && !tags.iter().any(|t| t == "stealth") {
            tags.push("stealth".to_string());
        }
    }
    for sk in &u.pet_skills {
        let sk_l = sk.to_lowercase();
        if let Some(mapped) = kb.header.pet_skill_tags.get(&sk_l) {
            for tg in mapped {
                if !tags.iter().any(|t| t == tg) {
                    tags.push(tg.clone());
                }
            }
        }
        if rel_tags.contains(sk_l.as_str()) && !tags.iter().any(|t| t == &sk_l) {
            tags.push(sk_l);
        }
    }
    if u.has_perception() && !tags.iter().any(|t| t == "perception") {
        tags.push("perception".to_string());
    }
    if tags.is_empty() {
        tags.push(class_id_str(u));
    }
    tags
}

fn command_to_card_id(u: &BattleUnit, cmd: &TurnCommand) -> String {
    match cmd {
        TurnCommand::Defend | TurnCommand::Retreat => "core:defend".to_string(),
        TurnCommand::Protect { .. } => "core:protect".to_string(),
        TurnCommand::BasicAttack { .. } => "core:basic_attack".to_string(),
        TurnCommand::UseSkill { skill_id, .. } => skill_id.clone(),
        TurnCommand::UseArtifact { artifact_slot, .. } => u
            .artifacts
            .get(*artifact_slot as usize)
            .map(|a| a.artifact_id.clone())
            .unwrap_or_else(|| "core:basic_attack".to_string()),
        TurnCommand::UseMedicine { medicine_id, .. } => medicine_id.clone(),
        TurnCommand::SummonPet { loadout_slot } => format!("core:summon_slot_{loadout_slot}"),
    }
}

/// Filter strictly tactical no-op medicine/protect duplicates from `legal_commands_for`
/// while preserving 100% of skills, artifacts, attacks, summons, defends, and needed medicines.
fn is_tactically_relevant(view: &PartialBattleView<'_>, cmd: &TurnCommand) -> bool {
    match cmd {
        TurnCommand::UseMedicine { medicine_id, target } => {
            // Prefer higher-tier canonical medicines (`_a` / `_s`) over redundant `_c` duplicates
            if medicine_id.ends_with("_c") {
                return false;
            }
            let Some(tu) = view.engine.unit(*target) else { return false; };
            let Some(med) = view.data.medicine(medicine_id) else { return false; };
            if med.can_revive {
                !tu.alive && !tu.is_pet
            } else if medicine_id.contains("cleanse_seal") {
                is_any_sealed(&tu.statuses)
            } else if medicine_id.contains("cleanse_debuff") {
                !tu.statuses.is_empty()
            } else if medicine_id.contains("_mp_") {
                tu.mp * 2 < tu.stats.mp.max(1)
            } else {
                tu.hp * 100 < tu.stats.hp.max(1) * 85
            }
        }
        TurnCommand::Protect { ally } => {
            view.engine.unit(*ally).is_some_and(|au| au.hp * 100 < au.stats.hp.max(1) * 75)
        }
        _ => true,
    }
}

fn command_target_ref(actor: UnitRef, cmd: &TurnCommand) -> UnitRef {
    match cmd {
        TurnCommand::BasicAttack { target }
        | TurnCommand::UseSkill { target, .. }
        | TurnCommand::UseArtifact { target, .. }
        | TurnCommand::UseMedicine { target, .. } => *target,
        TurnCommand::Protect { ally } => *ally,
        TurnCommand::Defend | TurnCommand::SummonPet { .. } | TurnCommand::Retreat => actor,
    }
}

/// Extract fair-play `PartialBattleView` directly into `TurnInputs` + authoritative legal commands.
pub fn extract_partial_view_turn(view: &PartialBattleView<'_>, kb: &KbWeights) -> ExtractedViewTurn {
    let opp = opposite_side(view.side);
    let hp_div = kb.scale_f32("hp_div", 1.0).max(1e-6);
    let mp_div = kb.scale_f32("mp_div", 100.0).max(1e-6);
    let atk_div = kb.scale_f32("atk_div", 1.0).max(1e-6);
    let def_div = kb.scale_f32("def_div", 1.0).max(1e-6);
    let spd_div = kb.scale_f32("spd_div", 1.0).max(1e-6);
    let pet_atk_r = kb.scale_f32("pet_atk_hp_ratio", 0.28);
    let hero_atk_r = kb.scale_f32("hero_atk_hp_ratio", 0.25);
    let pet_def_r = kb.scale_f32("pet_def_hp_ratio", 0.14);
    let hero_def_r = kb.scale_f32("hero_def_hp_ratio", 0.16);
    let max_summons = kb.scale_f32("max_battle_summons", 0.0);
    let burn_bonus = kb.glob_base[3];
    let rel_tags: HashSet<&str> = kb.header.rel_tags.iter().map(String::as_str).collect();

    let mut ref_to_ent: HashMap<UnitRef, usize> = HashMap::with_capacity(20);
    let mut ent_sym = Vec::with_capacity(20 * SYM_DIM);
    let mut ent_tag = Vec::with_capacity(20 * SYM_DIM);
    let mut ent_tags2 = Vec::with_capacity(20 * 3 * SYM_DIM);
    let mut ent_num = Vec::with_capacity(20 * 16);
    let mut n_ent = 0usize;
    let mut alive_enemies = 0usize;
    let mut med_used_team = 0u32;

    for (side, is_ally) in [(view.side, true), (opp, false)] {
        for slot in 0..10u8 {
            let uref = UnitRef { side, slot };
            let Some(u) = view.engine.unit(uref) else {
                continue;
            };
            ref_to_ent.insert(uref, n_ent);
            n_ent += 1;
            if is_ally {
                med_used_team += u.medicine_tracker.battle_used as u32;
            } else if u.alive {
                alive_enemies += 1;
            }

            let cls = class_id_str(u);
            let mut hp = u.hp as f32;
            let mut mhp = (u.stats.hp as f32).max(1.0);
            let shd = u.shield as f32;
            let alive = if u.alive { 1.0 } else { 0.0 };
            let sealed = if is_any_sealed(&u.statuses) { 1.0 } else { 0.0 };
            let anti_rev = if u.statuses.iter().any(|s| {
                let k = s.key.to_lowercase();
                k.contains("forbid_revive") || k.contains("anti_revive")
            }) {
                1.0
            } else {
                0.0
            };
            let soul_burned = u.statuses.iter().any(|s| s.key.to_lowercase().contains("soul_burn"));
            let burn = if soul_burned
                || u.statuses.iter().any(|s| {
                    let k = s.key.to_lowercase();
                    k.contains("patk_up") || k.contains("matk_up") || k.contains("burn")
                })
            {
                1.0
            } else {
                0.0
            };
            let med_u = u.medicine_tracker.turn_used as f32;
            let raw_hp_ratio = hp / mhp;

            let (mut atk, dfn, spd, mp, rage) = if is_ally {
                let patk = u.stats.patk as f32;
                let matk = u.stats.matk as f32;
                let a = patk.max(matk).max(1.0);
                let d = 0.5 * (u.stats.pdef as f32 + u.stats.mdef as f32);
                (a, d, u.stats.spd as f32, u.mp as f32 / mp_div, u.rage as f32)
            } else {
                let a = mhp * if u.is_pet { pet_atk_r } else { hero_atk_r };
                let d = mhp * if u.is_pet { pet_def_r } else { hero_def_r };
                let sp = if u.is_pet { 450.0 } else { 650.0 };
                let is_sup = kb.is_support_class(&cls);
                let rg = if u.is_pet {
                    0.0
                } else {
                    (25.0 + 95.0 * (1.0 - raw_hp_ratio) + if is_sup { 45.0 } else { 0.0 }).min(140.0)
                };
                (a, d, sp, 600.0 / mp_div, rg)
            };

            let is_burned_core = soul_burned && burn_bonus > 0.0;
            if is_burned_core {
                atk *= 1.0 + burn_bonus;
            }
            if u.is_pet && alive > 0.5 && max_summons > 0.0 && !u.is_stealthed() && !is_burned_core {
                hp += 0.85 * 4600.0;
                mhp += 0.85 * 4600.0;
            }

            let tags = collect_unit_tags(u, kb, &rel_tags);
            ent_sym.extend_from_slice(&sym_vec("arch", &cls));
            ent_tag.extend_from_slice(&pool_sym_vec("tag", &tags));
            for ti in 0..3 {
                if let Some(tg) = tags.get(ti) {
                    ent_tags2.extend_from_slice(&sym_vec("tag", tg));
                } else {
                    ent_tags2.extend_from_slice(&[0.0f32; SYM_DIM]);
                }
            }
            ent_num.extend_from_slice(&[
                hp / hp_div,
                mhp / hp_div,
                hp / mhp,
                mp,
                atk / atk_div,
                dfn / def_div,
                spd / spd_div,
                shd / hp_div,
                rage,
                alive,
                if is_ally { 0.0 } else { 1.0 },
                if u.is_pet { 1.0 } else { 0.0 },
                sealed,
                burn,
                anti_rev,
                med_u,
            ]);
        }
    }

    let mut glob_num = kb.glob_base;
    glob_num[11] = view.turn as f32;
    glob_num[12] = alive_enemies as f32;
    glob_num[13] = (glob_num[6] - med_used_team as f32).max(0.0);

    let actors = view.alive_ally_units();
    let mut unit_cands = Vec::with_capacity(actors.len());
    let mut unit_commands = Vec::with_capacity(actors.len());

    for &actor in &actors {
        let ae = *ref_to_ent.get(&actor).unwrap_or(&0);
        let all_cmds = view.legal_commands_for(actor);
        let mut cmds: Vec<TurnCommand> = all_cmds
            .iter()
            .filter(|c| is_tactically_relevant(view, c))
            .cloned()
            .collect();
        if cmds.is_empty() {
            cmds = all_cmds;
        }
        let u_opt = view.engine.unit(actor);
        let mut cands = Vec::with_capacity(cmds.len());
        for cmd in &cmds {
            let cid = u_opt.map(|u| command_to_card_id(u, cmd)).unwrap_or_else(|| "core:defend".into());
            let ci = kb.lookup_card_idx(&cid);
            let tref = command_target_ref(actor, cmd);
            let ti = *ref_to_ent.get(&tref).unwrap_or(&ae);
            cands.push((ae, ci, ti));
        }
        unit_cands.push(cands);
        unit_commands.push(cmds);
    }

    ExtractedViewTurn {
        inputs: TurnInputs { n_ent, ent_sym, ent_tag, ent_tags2, ent_num, glob_num, unit_cands },
        actors,
        unit_commands,
    }
}

/// Update Tier-2 Fog-of-War `EpisodeFastWeights` from public post-turn `BattleEvent`s.
pub fn update_fast_weights_from_events(
    fw: &EpisodeFastWeights,
    observer_side: BattleSide,
    turn: u16,
    events: &[BattleEvent],
) -> EpisodeFastWeights {
    if events.is_empty() {
        return fw.clone();
    }
    let (h, dk, dv) = (fw.num_heads, fw.d_k, fw.d_v);
    let mut k = vec![0.0f32; h * dk];
    let mut v = vec![0.0f32; h * dv];
    let mut enemy_dmg = 0.0f32;
    let mut enemy_heals = 0.0f32;
    let mut enemy_seals = 0.0f32;
    let mut enemy_revives = 0.0f32;

    for ev in events {
        match ev {
            BattleEvent::DamageDealt { actor, amount, .. } if actor.side != observer_side => {
                enemy_dmg += (*amount as f32).ln_1p() * 0.1;
            }
            BattleEvent::Healed { target, amount, .. } if target.side != observer_side => {
                enemy_heals += (*amount as f32).ln_1p() * 0.1;
            }
            BattleEvent::StatusApplied { target, status_key, .. } => {
                let sl = status_key.to_lowercase();
                if target.side == observer_side && (sl.contains("seal") || sl.contains("chaos")) {
                    enemy_seals += 1.0;
                }
            }
            BattleEvent::Revived { target, .. } if target.side != observer_side => {
                enemy_revives += 1.0;
            }
            _ => {}
        }
    }
    let key_sym = sym_vec("fow_turn", &format!("t{}", turn % 16));
    let val_feats = [
        (enemy_dmg * 0.25).tanh(),
        (enemy_heals * 0.25).tanh(),
        (enemy_seals * 0.5).tanh(),
        (enemy_revives * 0.5).tanh(),
    ];
    for hi in 0..h {
        for j in 0..dk {
            k[hi * dk + j] = key_sym[(hi * 3 + j) % SYM_DIM];
        }
        for j in 0..dv {
            v[hi * dv + j] = val_feats[(hi + j) % val_feats.len()] * 0.25;
        }
    }
    fw.delta_rule_update(&k, &v, 0.35, 0.92)
}
