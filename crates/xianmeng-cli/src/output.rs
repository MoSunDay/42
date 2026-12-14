//! Single-line JSON output envelope, stable exit-code contract (`0 / 1 / 2 / 3`),
//! token-compact `< 500` token `state summary` builder, and machine-readable JSON Schema.

use game_data::{EquipSlot, GameData, MedicineCategory, PetRole};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared_proto::{CharSnapshot, GameErrorCode};

/// Stable CLI exit-code contract for OpenCoder Agent Loop and shell orchestration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum CliExitCode {
    /// Normal completion (including `events wait` clean timeout with no interrupt).
    Ok = 0,
    /// Transport / TCP / WebSocket / local I/O / argument failure.
    Network = 1,
    /// Authoritative game business rule rejection (`ServerMsg::Error` or client redline guard).
    BusinessRejected = 2,
    /// Blocking `events wait` matched a high-value interrupt event requiring Agent decision!
    EventInterrupt = 3,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliErrorDetail {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub message: String,
}

/// Strictly single-line JSON stdout payload emitted by every `xianmeng-cli` invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliOutput {
    pub ok: bool,
    pub exit_code: i32,
    pub cmd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<CliErrorDetail>,
}

impl CliOutput {
    pub fn ok(cmd: impl Into<String>, data: Value) -> Self {
        Self {
            ok: true,
            exit_code: CliExitCode::Ok as i32,
            cmd: cmd.into(),
            data: Some(data),
            error: None,
        }
    }

    pub fn interrupt(cmd: impl Into<String>, data: Value) -> Self {
        Self {
            ok: true,
            exit_code: CliExitCode::EventInterrupt as i32,
            cmd: cmd.into(),
            data: Some(data),
            error: None,
        }
    }

    pub fn network_err(cmd: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            exit_code: CliExitCode::Network as i32,
            cmd: cmd.into(),
            data: None,
            error: Some(CliErrorDetail {
                kind: "network".into(),
                code: None,
                message: message.into(),
            }),
        }
    }

    pub fn business_err(
        cmd: impl Into<String>,
        code: Option<GameErrorCode>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            ok: false,
            exit_code: CliExitCode::BusinessRejected as i32,
            cmd: cmd.into(),
            data: None,
            error: Some(CliErrorDetail {
                kind: "business_rule".into(),
                code: code.map(|c| format!("{c:?}")),
                message: message.into(),
            }),
        }
    }

    /// Render strictly as a single line of compact JSON (no embedded newlines).
    pub fn to_single_line_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| {
            r#"{"ok":false,"exit_code":1,"cmd":"internal","error":{"kind":"serialize","message":"json encode failed"}}"#.to_string()
        })
    }
}

fn slot_short(s: EquipSlot) -> &'static str {
    match s {
        EquipSlot::Weapon => "wpn",
        EquipSlot::Helmet => "hlm",
        EquipSlot::Armor => "arm",
        EquipSlot::Necklace => "nck",
        EquipSlot::Belt => "blt",
        EquipSlot::Boots => "bts",
    }
}

/// Build an ultra-compact `state summary` JSON payload guaranteed to stay well under 500 tokens
/// even with 6 equipped items, 10 equipped artifacts, 7 daily activity quotas, and 5 pets!
pub fn build_compact_state_summary(snap: &CharSnapshot, data: &GameData) -> Value {
    let gear: Vec<Value> = snap
        .equipment
        .iter()
        .filter(|e| e.equipped)
        .map(|e| {
            let mut row = json!({
                "s": slot_short(e.slot),
                "g": format!("{:?}", e.grade),
                "gl": e.gem_level,
            });
            if e.potential_active {
                row["pot"] = json!(true);
                row["ext"] = json!(e.extension_charges);
            }
            row
        })
        .collect();

    let mut arts: Vec<Value> = snap
        .artifacts
        .iter()
        .filter_map(|a| {
            let slot = a.equipped_slot?;
            let short_id = a.artifact_id.strip_prefix("art_").unwrap_or(&a.artifact_id);
            Some(json!([slot, short_id, a.charges]))
        })
        .collect();
    arts.sort_by_key(|v| v[0].as_u64().unwrap_or(99));

    let quotas: Vec<Value> = data
        .activities
        .activities
        .iter()
        .map(|act| {
            let q = snap
                .daily_quotas
                .iter()
                .find(|x| x.activity_id == act.id);
            let used = q.map(|x| x.used_today).unwrap_or(0);
            let lim = q.map(|x| x.daily_limit).unwrap_or(act.daily_limit);
            let rem = lim.saturating_sub(used);
            json!([act.id, rem, lim])
        })
        .collect();

    let low_charge_slots: Vec<u8> = snap
        .artifacts
        .iter()
        .filter_map(|a| {
            if a.charges <= 2 {
                a.equipped_slot
            } else {
                None
            }
        })
        .collect();

    let mut pets: Vec<Value> = snap
        .pets
        .iter()
        .filter_map(|p| {
            let slot = p.loadout_slot?;
            let r = match p.role {
                PetRole::SpeedSupport => "spd",
                PetRole::TurtleTank => "trt",
                PetRole::ShieldGuard => "shd",
                PetRole::PhysicalBurst => "phy",
                PetRole::MagicFinisher => "mag",
            };
            Some(json!([slot, r, format!("{:?}", p.grade), p.aptitude]))
        })
        .collect();
    pets.sort_by_key(|v| v[0].as_u64().unwrap_or(99));

    let mut med_counts = [0u32; 4]; // [HealHp, RestoreMp, CleanseSeal, CleanseDebuff]
    for m in &snap.medicines {
        let idx = match m.category {
            MedicineCategory::HealHp => 0,
            MedicineCategory::RestoreMp => 1,
            MedicineCategory::CleanseSeal => 2,
            MedicineCategory::CleanseDebuff => 3,
        };
        med_counts[idx] = med_counts[idx].saturating_add(m.count);
    }

    let bag_stacks = snap
        .inventory
        .stacks
        .iter()
        .filter(|s| s.container == shared_proto::ItemContainer::Bag && s.count > 0)
        .count();
    let wh_stacks = snap
        .inventory
        .stacks
        .iter()
        .filter(|s| s.container == shared_proto::ItemContainer::Warehouse && s.count > 0)
        .count();
    let box_cnt: u32 = snap
        .inventory
        .stacks
        .iter()
        .filter(|s| {
            s.container == shared_proto::ItemContainer::Bag
                && data
                    .items
                    .resolve(&s.item_def_id)
                    .is_some_and(|d| d.category == game_data::ItemCategory::Container)
        })
        .map(|s| s.count)
        .sum();

    json!({
        "cid": snap.char_id,
        "cls": format!("{:?}", snap.class_id),
        "map": [snap.map_id, snap.pos_x, snap.pos_y],
        "ag": snap.silver,
        "jade": snap.spirit_anchor_jades,
        "gid": snap.guild_id,
        "st": [
            snap.stats.hp,
            snap.stats.mp,
            snap.stats.patk,
            snap.stats.pdef,
            snap.stats.matk,
            snap.stats.mdef,
            snap.stats.spd
        ],
        "forge_sacrifice": {
            "bing": snap.forge_sacrifice.bing_count,
            "yi": snap.forge_sacrifice.yi_count,
            "jia": snap.forge_sacrifice.jia_count,
            "val": snap.forge_sacrifice.sacrifice_value,
            "max": snap.forge_sacrifice.max_value,
            "floor": snap.forge_sacrifice.guaranteed_min_grade.map(|g| g.zh_name()),
        },
        "gear": gear,
        "art": arts,
        "low_art": low_charge_slots,
        "pets": pets,
        "med": med_counts,
        "inv": [bag_stacks, wh_stacks, box_cnt, snap.burn_renewal_elixirs, snap.pet_upgrade_pills],
        "q": quotas
    })
}

/// Conservative LLM BPE token estimator (counts CJK chars as 1.5 tokens and ASCII/JSON
/// tokens conservatively so `< 500` guarantees real-world GPT/Gemini/Claude budget compliance).
pub fn estimate_tokens(text: &str) -> usize {
    let mut tokens_x2: usize = 0;
    let mut ascii_run: usize = 0;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            ascii_run += 1;
        } else {
            if ascii_run > 0 {
                // ~1 token per 4 ASCII chars (ceil)
                tokens_x2 += ascii_run.div_ceil(4) * 2;
                ascii_run = 0;
            }
            if ch.is_ascii_whitespace() {
                // folded into adjacent token
            } else if ch.is_ascii_punctuation() {
                tokens_x2 += 1; // ~0.5 token per JSON punctuation char
            } else {
                tokens_x2 += 3; // ~1.5 tokens per CJK / non-ASCII char
            }
        }
    }
    if ascii_run > 0 {
        tokens_x2 += ascii_run.div_ceil(4) * 2;
    }
    tokens_x2.div_ceil(2)
}

/// Machine-readable JSON Schema + Exit Code contract for all `xianmeng-cli` commands.
pub fn cli_json_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "xianmeng-cli Output & Command Contract",
        "protocol_version": shared_proto::PROTOCOL_VERSION,
        "exit_codes": {
            "0": "Ok — command succeeded (or events wait timed out cleanly)",
            "1": "Network — transport, socket, handshake, auth config, or local I/O failure",
            "2": "BusinessRejected — game rule / redline rejection (e.g. GradeBelowATradeForbidden, PotentialActivationRequired, TargetIsMapOwnerProtected)",
            "3": "EventInterrupt — blocking events wait received a subscribed high-value AgentAlert requiring LLM decision"
        },
        "envelope": {
            "type": "object",
            "required": ["ok", "exit_code", "cmd"],
            "properties": {
                "ok": { "type": "boolean" },
                "exit_code": { "type": "integer", "enum": [0, 1, 2, 3] },
                "cmd": { "type": "string" },
                "data": { "type": "object" },
                "error": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string" },
                        "code": { "type": "string" },
                        "message": { "type": "string" }
                    }
                }
            }
        },
        "commands": [
            "schema",
            "auth.register",
            "auth.login",
            "auth.create-char",
            "auth.talents",
            "state.summary",
            "status",
            "inventory.list",
            "item.list",
            "item.info",
            "item.use",
            "item.stash",
            "item.withdraw",
            "item.sort",
            "item.open",
            "item.salvage-bound",
            "life.profile",
            "life.learn",
            "life.respec",
            "life.leaderboard",
            "life.craft",
            "life.talisman.craft",
            "life.talisman.use",
            "life.commissions",
            "life.commission.create",
            "life.commission.accept",
            "life.commission.cancel",
            "challenge.offer",
            "challenge.start",
            "challenge.records",
            "market.quote",
            "market.list",
            "market.list-stack",
            "market.buy",
            "market.cancel",
            "map.scan",
            "move",
            "equip",
            "gem.synth",
            "gem.socket",
            "gem.activate-potential",
            "jade.extend",
            "enlighten",
            "salvage",
            "artifact.equip",
            "artifact.unequip",
            "artifact.recharge",
            "pet.equip",
            "pet.wash",
            "medicine.restock",
            "guild.status",
            "guild.create",
            "guild.join",
            "guild.approve",
            "guild.kick",
            "guild.set-rank",
            "guild.set-notice",
            "guild.leave",
            "guild.chat",
            "guild.war-signup",
            "chat.send",
            "daily.status",
            "party.recruit",
            "party.search",
            "war.status",
            "pvp.challenge",
            "auto-combat.set",
            "events.wait",
            "auto.tower",
            "auto.taixu_labyrinth",
            "auto.five_peaks_purge",
            "auto.hunt",
            "auto.escort",
            "auto.prepare-war",
            "pet-realm.status",
            "pet-realm.enter",
            "pet-realm.use-lure",
            "pet-realm.patrol",
            "pet-realm.engage",
            "battle.capture",
            "auto.spar",
            "auto.pet_realm_hunt",
            "agent.personas",
            "agent.skill",
            "agent.run"
        ],
        "challenge_star_option": {
            "flag": "--star",
            "accepted_values": ["1", "2", "3", "4", "5", "6", "7", "wu-", "wu", "ding", "bing", "yi", "jia", "jia+", "戊-", "戊", "丁", "丙", "乙", "甲", "甲+"],
            "default_behavior": "Auto-recommended via xiantier::recommend_star_for_char or server default_star",
            "supported_commands": [
                "challenge.start",
                "auto.tower",
                "auto.taixu_labyrinth",
                "auto.five_peaks_purge",
                "auto.hunt",
                "auto.spar"
            ]
        }
    })
}
