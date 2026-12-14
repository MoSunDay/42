//! Structured `xianmeng-cli life ...` subcommands for XianLife perception,
//! crafting, vigor talisman conversion, leaderboards, and 仙坊代工 commissions.

use clap::Subcommand;
use shared_proto::{LifeCommissionPayload, WireLifeSkillKind};

#[derive(Debug, Subcommand)]
pub enum LifeAction {
    /// Inspect character's XianLife profile (profession, vigor, season/lifetime score, rank & bonus)
    Profile,
    /// Learn one of the 4 mutually-exclusive life skills (`equip|alchemy|artifact|taming`)
    Learn {
        #[arg(long)]
        kind: String,
    },
    /// Respec to another life skill (requires `--confirmed`, 7-day cooldown, 100k silver, season score wipe)
    Respec {
        #[arg(long)]
        kind: String,
        #[arg(long)]
        confirmed: bool,
    },
    /// Query seasonal ranking leaderboard (`equip|alchemy|artifact|taming`)
    Leaderboard {
        #[arg(long)]
        kind: String,
        #[arg(long, default_value_t = 1)]
        page: u16,
        #[arg(long, default_value_t = 20)]
        page_size: u16,
    },
    /// Execute a life-skill production action (`forge|brew|artifact|essence|book|fuse`)
    Craft {
        /// Action kind: `forge` | `brew` | `artifact` | `essence` | `book` | `fuse`
        #[arg(long)]
        action: String,
        #[arg(long)]
        recipe: Option<String>,
        #[arg(long)]
        appearance: Option<String>,
        #[arg(long)]
        artifact: Option<String>,
        #[arg(long)]
        pet_id: Option<u64>,
        #[arg(long)]
        skill: Option<String>,
        #[arg(long)]
        protect: Option<String>,
        #[arg(long)]
        sub_pet_id: Option<u64>,
    },
    /// Crystallize surplus vigor into tradable 凝精灵符 or consume talismans to restore vigor
    Talisman {
        #[command(subcommand)]
        action: LifeTalismanAction,
    },
    /// Query 仙坊代工 open/personal commissions
    Commissions {
        #[arg(long)]
        kind: Option<String>,
        /// Show all open market commissions (default when `--mine` is not set)
        #[arg(long)]
        open: bool,
        /// Show only commissions posted by or targeted to this character
        #[arg(long)]
        mine: bool,
    },
    /// Create, accept, or cancel a 仙坊代工 commission order
    Commission {
        #[command(subcommand)]
        action: LifeCommissionAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum LifeTalismanAction {
    /// Convert 100 vigor + 2,000 silver per talisman into unbound Bing-grade 凝精灵符
    Craft {
        #[arg(long, default_value_t = 1)]
        count: u32,
    },
    /// Consume 凝精灵符 to restore +80 vigor each (max 5/day)
    Use {
        #[arg(long, default_value_t = 1)]
        count: u32,
    },
}

#[derive(Debug, Subcommand)]
pub enum LifeCommissionAction {
    /// Post an escrowed 仙坊代工 commission order
    Create {
        /// Payload kind: `forge` | `brew` | `artifact` | `essence` | `book` | `fuse`
        #[arg(long)]
        action: String,
        /// Crafter service fee in silver
        #[arg(long)]
        fee: u64,
        /// Optional targeted master char_id (omit for open public board)
        #[arg(long)]
        target_crafter: Option<u64>,
        #[arg(long)]
        recipe: Option<String>,
        #[arg(long)]
        appearance: Option<String>,
        #[arg(long)]
        artifact: Option<String>,
        #[arg(long)]
        pet_id: Option<u64>,
        #[arg(long)]
        skill: Option<String>,
        #[arg(long)]
        protect: Option<String>,
        #[arg(long)]
        sub_pet_id: Option<u64>,
    },
    /// Accept and immediately execute an open commission using crafter vigor & rank bonus
    Accept {
        #[arg(long)]
        id: u64,
    },
    /// Cancel own open commission and refund escrowed materials & silver
    Cancel {
        #[arg(long)]
        id: u64,
    },
}

/// Pure parser accepting canonical English and Chinese profession aliases.
pub fn parse_life_kind(raw: &str) -> Result<WireLifeSkillKind, String> {
    match raw.trim().to_lowercase().as_str() {
        "equip" | "equip_forge" | "forge" | "打造" | "打造装备" | "神匠" => {
            Ok(WireLifeSkillKind::EquipForge)
        }
        "alchemy" | "brew" | "炼丹" | "丹师" | "丹圣" => Ok(WireLifeSkillKind::Alchemy),
        "artifact" | "artifact_craft" | "炼器" | "法器" | "天工" => {
            Ok(WireLifeSkillKind::ArtifactCraft)
        }
        "taming" | "beast_taming" | "训兽" | "御灵" => Ok(WireLifeSkillKind::BeastTaming),
        other => Err(format!(
            "unknown life skill kind '{other}' (use equip|alchemy|artifact|taming)"
        )),
    }
}

/// Pure constructor validating CLI craft/commission payload arguments.
#[allow(clippy::too_many_arguments)]
pub fn build_life_commission_payload(
    action: &str,
    recipe: Option<&str>,
    appearance: Option<&str>,
    artifact: Option<&str>,
    pet_id: Option<u64>,
    skill: Option<&str>,
    protect: Option<&str>,
    sub_pet_id: Option<u64>,
) -> Result<LifeCommissionPayload, String> {
    match action.trim().to_lowercase().as_str() {
        "forge" | "forge_equip" => Ok(LifeCommissionPayload::ForgeEquip {
            recipe_id: recipe.unwrap_or("forge_equip_standard").to_string(),
            appearance_id: appearance.unwrap_or("app_armor_qingyun_robe").to_string(),
        }),
        "brew" | "brew_medicine" => Ok(LifeCommissionPayload::BrewMedicine {
            recipe_id: recipe.unwrap_or("alchemy_heal_bing").to_string(),
        }),
        "artifact" | "craft_artifact" => Ok(LifeCommissionPayload::CraftArtifact {
            recipe_id: recipe.unwrap_or("artifact_minor_tactic").to_string(),
            artifact_id: artifact.unwrap_or("art_suohun_bell").to_string(),
        }),
        "essence" | "refine_essence" => Ok(LifeCommissionPayload::RefineArtifactEssence {
            recipe_id: recipe.unwrap_or("artifact_refine_essence_minor").to_string(),
        }),
        "book" | "tame_book" => {
            let pid = pet_id.ok_or_else(|| "--pet-id is required for action=book".to_string())?;
            let sk = skill
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "--skill is required for action=book".to_string())?;
            Ok(LifeCommissionPayload::TameLearnBook {
                pet_id: pid,
                low_skill_id: sk.to_string(),
                protected_skill_id: protect.map(ToString::to_string),
            })
        }
        "fuse" | "tame_fuse" => {
            let main = pet_id.ok_or_else(|| "--pet-id is required for action=fuse".to_string())?;
            let sub =
                sub_pet_id.ok_or_else(|| "--sub-pet-id is required for action=fuse".to_string())?;
            Ok(LifeCommissionPayload::TameFusePets {
                main_pet_id: main,
                sub_pet_id: sub,
            })
        }
        other => Err(format!(
            "unknown life action '{other}' (use forge|brew|artifact|essence|book|fuse)"
        )),
    }
}
