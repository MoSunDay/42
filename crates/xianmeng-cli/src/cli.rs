//! Complete `clap` CLI definition for `xianmeng-cli`:
//! compact perception, full atomic game actions, blocking event wakeup, and JSON schema export.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use game_data::{ClassId, EnlightenmentSchool, GemKind, Grade, PartyEffectKind};
use shared_proto::{
    AgentEventKind, AutoCombatPreset, GuildRank, PartyGoalTag, TalentAllocation,
};

#[derive(Debug, Parser)]
#[command(
    name = "xianmeng-cli",
    version,
    about = "Structured single-JSON automation CLI for 《仙盟斩道》 OpenCoder Agents"
)]
pub struct CliArgs {
    /// Game server address (host:port or ws://host:port/ws)
    #[arg(long, global = true)]
    pub server: Option<String>,

    /// Account username (alternative to --token / --session-file)
    #[arg(long, global = true)]
    pub username: Option<String>,

    /// Account password
    #[arg(long, global = true)]
    pub password: Option<String>,

    /// Existing session token for fast resume
    #[arg(long, global = true)]
    pub token: Option<String>,

    /// Optional local JSON session cache file
    #[arg(long, global = true)]
    pub session_file: Option<PathBuf>,

    #[command(subcommand)]
    pub command: CliCommand,
}

#[derive(Debug, Subcommand)]
pub enum CliCommand {
    /// Print complete JSON Schema and exit-code contract (`0 / 1 / 2 / 3`)
    Schema,

    /// Account auth, character creation, and 6-point tactical specialization
    Auth {
        #[command(subcommand)]
        action: AuthAction,
    },

    /// Compact perception snapshots (strictly < 500 tokens for `state summary`)
    State {
        #[command(subcommand)]
        action: StateAction,
    },

    /// Unified single-JSON status & canonical `inventory` perception (`status --json`)
    Status {
        #[arg(long)]
        json: bool,
    },

    /// Unified `ItemDefId`-driven item inspection, usage, bag/warehouse & box opening
    Item {
        #[command(subcommand)]
        action: crate::cli_item::ItemAction,
    },

    /// Inventory inspection with optional Grade filter (e.g. `--grade A,S`)
    Inventory {
        #[command(subcommand)]
        action: InventoryAction,
    },

    /// Grade A+ Market price quotes, listing, buying, and cancellation
    Market {
        #[command(subcommand)]
        action: MarketAction,
    },

    /// Scan current or target map PVP status, owner guild, and nearby AOI players
    Map {
        #[command(subcommand)]
        action: MapAction,
    },

    /// Switch map and/or move to tile coordinates
    Move {
        #[arg(long)]
        map: Option<String>,
        #[arg(long)]
        x: Option<u16>,
        #[arg(long)]
        y: Option<u16>,
    },

    /// Equip an equipment piece from bag
    Equip {
        #[arg(long)]
        item_id: u64,
    },

    /// Gem synthesis, Lv1..6/Lv7..10 socketing, and mandatory `--confirm` potential activation
    Gem {
        #[command(subcommand)]
        action: GemAction,
    },

    /// Consume S-grade 「太虚定灵玉」 to extend potential equipment destruction by +1 guild war
    Jade {
        #[command(subcommand)]
        action: JadeAction,
    },

    /// Apply an enlightenment stone onto an equipment piece
    Enlighten {
        #[arg(long)]
        equip_id: u64,
        #[arg(long)]
        school: String,
        #[arg(long)]
        grade: String,
    },

    /// Salvage a bound C/B item into salvage dust
    Salvage {
        #[arg(long)]
        item_id: u64,
    },

    /// 10-slot tactical artifact equip, unequip, and same-template recharge
    Artifact {
        #[command(subcommand)]
        action: ArtifactAction,
    },

    /// 20-slot carried summon pet loadout (max 5 battle summons) & pure-aptitude wash pill management
    Pet {
        #[command(subcommand)]
        action: PetAction,
    },

    /// 4-category battle medicine audit & restock (`HealHp`/`RestoreMp`/`CleanseSeal`/`CleanseDebuff`)
    Medicine {
        #[command(subcommand)]
        action: MedicineAction,
    },

    /// Guild management, channel chat, and M06..M10 guild war signup
    Guild {
        #[command(subcommand)]
        action: GuildAction,
    },

    /// 5-member Party, leader trail follow, and free 5×3 formation + 5-effect management
    Party {
        #[command(subcommand)]
        action: PartyAction,
    },

    /// Guild war live epoch, stage, and M06..M10 territory standings
    War {
        #[command(subcommand)]
        action: WarAction,
    },

    /// Wild PVP challenge (subject to 50% PVP & conqueror one-way privilege redlines)
    Pvp {
        #[command(subcommand)]
        action: PvpAction,
    },

    /// Configure engineered auto-combat preset (`manual|conservative|balanced|guild_war_all_in`)
    AutoCombat {
        #[command(subcommand)]
        action: AutoCombatAction,
    },

    /// Blocking low-power event waiter (`exit 3` on high-value interrupt, `exit 0` on clean timeout)
    Events {
        #[command(subcommand)]
        action: EventsAction,
    },

    /// Deterministic zero-LLM Playbook Runner macros (completes entire gameplay loops in 1 call)
    Auto {
        #[command(subcommand)]
        action: AutoAction,
    },

    /// OpenCoder Strategic Agent Loop (6 behavioral personas + low-frequency <= 4 LLM/hr wakeup loop)
    Agent {
        #[command(subcommand)]
        action: AgentAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum AuthAction {
    Register {
        #[arg(long)]
        username: String,
        #[arg(long)]
        password: String,
    },
    Login {
        #[arg(long)]
        username: String,
        #[arg(long)]
        password: String,
    },
    CreateChar {
        #[arg(long)]
        name: String,
        #[arg(long)]
        class: String,
    },
    Talents {
        /// Comma-separated `talent_id:rank` pairs (sum <= 6)
        #[arg(long)]
        alloc: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum StateAction {
    Summary,
}

#[derive(Debug, Subcommand)]
pub enum InventoryAction {
    List {
        /// Optional comma-separated grade filter, e.g. `A,S`
        #[arg(long)]
        grade: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MarketAction {
    Quote {
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        grade: Option<String>,
        #[arg(long)]
        keyword: Option<String>,
    },
    List {
        #[arg(long)]
        item_id: u64,
        #[arg(long)]
        price: u64,
    },
    /// List unbound Bing+ stackable items by per-unit price (`market list-stack <item_def_id> <qty> <price>`)
    ListStack {
        item_def_id: String,
        qty: u32,
        price: u64,
    },
    Buy {
        #[arg(long)]
        listing_id: u64,
    },
    Cancel {
        #[arg(long)]
        listing_id: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum MapAction {
    Scan {
        #[arg(long)]
        map: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum GemAction {
    Synth {
        #[arg(long)]
        kind: String,
        #[arg(long)]
        level: u8,
    },
    Socket {
        #[arg(long)]
        equip_id: u64,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        level: u8,
    },
    ActivatePotential {
        #[arg(long)]
        equip_id: u64,
        /// Mandatory acknowledgement of post-war destruction risk
        #[arg(long, default_value_t = false)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum JadeAction {
    Extend {
        #[arg(long)]
        equip_id: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum ArtifactAction {
    Equip {
        #[arg(long)]
        item_id: u64,
        #[arg(long)]
        slot: u8,
    },
    Unequip {
        #[arg(long)]
        slot: u8,
    },
    Recharge {
        #[arg(long)]
        slot: u8,
        #[arg(long)]
        sacrifice_id: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum PetAction {
    Equip {
        #[arg(long)]
        pet_id: u64,
        #[arg(long)]
        slot: u8,
    },
    Wash {
        #[arg(long)]
        pet_id: u64,
    },
    /// Fuse two unburned pets (65% main / 35% sub, max 9 skills / 2 specials, 25,000 silver)
    Fuse {
        #[arg(long)]
        main_pet_id: u64,
        #[arg(long)]
        sub_pet_id: u64,
    },
    /// Consume 1 化灵丹 to randomly upgrade 1 Low general skill to High (+7 rating)
    UpgradePill {
        #[arg(long)]
        pet_id: u64,
    },
    /// Teach a Low general skill book (低级灵诀) to an unburned pet
    LearnBook {
        #[arg(long)]
        pet_id: u64,
        #[arg(long)]
        skill_id: String,
    },
    /// Ignite Pet Burn (+10% all 7 base stats; permanently disappears after World Guild War)
    Burn {
        #[arg(long)]
        pet_id: u64,
        #[arg(long, default_value_t = false)]
        confirm: bool,
    },
    /// Release an unburned pet for 化灵丹 fragments
    Release {
        #[arg(long)]
        pet_id: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum MedicineAction {
    Restock {
        /// Minimum battle medicines desired across all 4 categories (default: 10 total)
        #[arg(long, default_value_t = 10)]
        min_total: u32,
    },
}

#[derive(Debug, Subcommand)]
pub enum GuildAction {
    Status,
    Create {
        #[arg(long)]
        name: String,
    },
    Join {
        #[arg(long)]
        guild_id: u64,
    },
    Approve {
        #[arg(long)]
        char_id: u64,
    },
    Kick {
        #[arg(long)]
        char_id: u64,
    },
    SetRank {
        #[arg(long)]
        char_id: u64,
        #[arg(long)]
        rank: String,
    },
    SetNotice {
        #[arg(long)]
        notice: String,
    },
    Leave,
    Chat {
        #[arg(long)]
        message: String,
    },
    WarSignup {
        #[arg(long)]
        map: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum WarAction {
    Status,
}

#[derive(Debug, Subcommand)]
pub enum PvpAction {
    Challenge {
        #[arg(long)]
        target_char_id: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum AutoCombatAction {
    Set {
        #[arg(long)]
        preset: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum EventsAction {
    Wait {
        /// Comma-separated event kinds: `s_grade_drop,ambush,war_countdown,charge_low,guild_ping,quota_done`
        #[arg(long)]
        on: String,
        /// Max wait time in seconds before returning exit code 0 (`timed_out: true`)
        #[arg(long, default_value_t = 300)]
        timeout: u64,
        /// Optional map to enter before blocking (so wild PVP / AOI events arrive cleanly)
        #[arg(long)]
        map: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum AutoAction {
    /// Auto-climb Nine Heavens Tower up to daily 10-floor reward cap
    Tower {
        #[arg(long, default_value_t = false)]
        until_cap: bool,
        #[arg(long, default_value = "balanced")]
        profile: String,
        #[arg(long, default_value_t = 120)]
        max_secs: u64,
    },
    /// Heuristic 25-step fog-of-war exploration of Taixu Labyrinth
    #[command(name = "taixu_labyrinth", alias = "taixu-labyrinth")]
    TaixuLabyrinth {
        #[arg(long, default_value = "greedy-chest")]
        strategy: String,
        #[arg(long, default_value_t = 120)]
        max_secs: u64,
    },
    /// 5-stage mechanism Boss clear of Five Peaks Purge
    #[command(name = "five_peaks_purge", alias = "five-peaks-purge")]
    FivePeaksPurge {
        #[arg(long, default_value_t = false)]
        match_team: bool,
        #[arg(long, default_value = "aggressive")]
        profile: String,
        #[arg(long, default_value_t = 120)]
        max_secs: u64,
    },
    /// Timed multi-map patrol & contention hunt for Star Mansions or Hexagram Trials
    Hunt {
        #[arg(long)]
        mode: String,
        #[arg(long, default_value = "all")]
        maps: String,
        #[arg(long, default_value_t = 600)]
        max_wait: u64,
        #[arg(long, default_value = "alert")]
        on_ambush: String,
    },
    /// Open-PVP Spirit Convoy waypoint march with ambush fight/alert policy
    Escort {
        #[arg(long)]
        map: String,
        #[arg(long, default_value = "alert")]
        on_ambush: String,
        #[arg(long, default_value_t = 120)]
        max_secs: u64,
    },
    /// Declarative war-prep batch executor (`--plan @war-plan.json`)
    #[command(name = "prepare-war", alias = "prepare_war")]
    PrepareWar {
        #[arg(long)]
        plan: String,
    },
    /// Daily Dao Sparring practice (2/day cap, 0 artifact charge cost)
    Spar {
        #[arg(long, default_value_t = false)]
        until_cap: bool,
        #[arg(long, default_value_t = 60)]
        max_secs: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum AgentAction {
    /// List all 6 built-in strategic persona templates & preferences
    Personas,
    /// Print embedded `skills/xianmeng-player/SKILL.md` path/summary
    Skill,
    /// Run the low-frequency strategic Agent Loop (<= 4 LLM calls/hour)
    Run {
        #[arg(long, default_value = "guild_commander")]
        persona: String,
        #[arg(long, default_value_t = 2.0)]
        sim_hours: f64,
        #[arg(long, default_value_t = 4)]
        max_llm_per_hour: u32,
        #[arg(long, default_value_t = 4)]
        cycles: u32,
        /// Optional external OpenCoder server URL (omitted -> deterministic local persona brain)
        #[arg(long)]
        opencoder_server: Option<String>,
        #[arg(long, default_value_t = false)]
        enable_events_wait: bool,
    },
}

pub fn parse_class_id(s: &str) -> Result<ClassId, String> {
    match s.trim().to_lowercase().as_str() {
        "lingxu" | "封" => Ok(ClassId::Lingxu),
        "tianjian" | "物理" => Ok(ClassId::Tianjian),
        "xuanlei" | "法系" => Ok(ClassId::Xuanlei),
        "jishi" | "医生" => Ok(ClassId::Jishi),
        other => Err(format!("unknown class '{other}' (use lingxu|tianjian|xuanlei|jishi)")),
    }
}

pub fn parse_grade(s: &str) -> Result<Grade, String> {
    Grade::parse_flex(s)
        .ok_or_else(|| format!("unknown grade '{s}' (use 甲|乙|丙|丁|戊 or Jia|Yi|Bing|Ding|Wu)"))
}

pub fn parse_grades_csv(s: &str) -> Result<Vec<Grade>, String> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let t = part.trim();
        if !t.is_empty() {
            out.push(parse_grade(t)?);
        }
    }
    if out.is_empty() {
        return Err("empty grade filter".into());
    }
    Ok(out)
}

pub fn parse_gem_kind(s: &str) -> Result<GemKind, String> {
    match s.trim().to_lowercase().as_str() {
        "chiyang" | "赤阳石" => Ok(GemKind::Chiyang),
        "xuanling" | "玄灵珠" => Ok(GemKind::Xuanling),
        "xuantie" | "玄铁晶" => Ok(GemKind::Xuantie),
        "biyu" | "碧玉髓" => Ok(GemKind::Biyu),
        "liufeng" | "流风石" => Ok(GemKind::Liufeng),
        "changsheng" | "长生琥珀" => Ok(GemKind::Changsheng),
        other => Err(format!(
            "unknown gem kind '{other}' (use chiyang|xuanling|xuantie|biyu|liufeng|changsheng)"
        )),
    }
}

pub fn parse_enlightenment_school(s: &str) -> Result<EnlightenmentSchool, String> {
    match s.trim().to_lowercase().as_str() {
        "yanyang" | "炎阳" => Ok(EnlightenmentSchool::Yanyang),
        "jifeng" | "疾风" => Ok(EnlightenmentSchool::Jifeng),
        "qinglian" | "青莲" => Ok(EnlightenmentSchool::Qinglian),
        "youming" | "幽冥" => Ok(EnlightenmentSchool::Youming),
        other => Err(format!(
            "unknown enlightenment school '{other}' (use yanyang|jifeng|qinglian|youming)"
        )),
    }
}

pub fn parse_guild_rank(s: &str) -> Result<GuildRank, String> {
    match s.trim().to_lowercase().as_str() {
        "leader" | "帮主" => Ok(GuildRank::Leader),
        "vice" | "vice_leader" | "副帮主" => Ok(GuildRank::ViceLeader),
        "captain" | "war_captain" | "帮战指挥" => Ok(GuildRank::WarCaptain),
        "member" | "帮众" => Ok(GuildRank::Member),
        other => Err(format!(
            "unknown guild rank '{other}' (use leader|vice|captain|member)"
        )),
    }
}

pub fn parse_auto_combat_preset(s: &str) -> Result<AutoCombatPreset, String> {
    match s.trim().to_lowercase().as_str() {
        "manual" => Ok(AutoCombatPreset::Manual),
        "conservative" | "conserve" => Ok(AutoCombatPreset::Conservative),
        "balanced" | "balance" => Ok(AutoCombatPreset::Balanced),
        "guild_war_all_in" | "all_in" | "aggressive" => Ok(AutoCombatPreset::GuildWarAllIn),
        other => Err(format!(
            "unknown auto-combat preset '{other}' (use manual|conservative|balanced|guild_war_all_in)"
        )),
    }
}

pub fn parse_event_kinds_csv(s: &str) -> Result<Vec<AgentEventKind>, String> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let t = part.trim().to_lowercase();
        if t.is_empty() {
            continue;
        }
        let k = match t.as_str() {
            "s_grade_drop" => AgentEventKind::SGradeDrop,
            "ambush" => AgentEventKind::Ambush,
            "war_countdown" => AgentEventKind::WarCountdown,
            "charge_low" => AgentEventKind::ChargeLow,
            "guild_ping" => AgentEventKind::GuildPing,
            "quota_done" => AgentEventKind::QuotaDone,
            other => {
                return Err(format!(
                    "unknown event kind '{other}' (use s_grade_drop,ambush,war_countdown,charge_low,guild_ping,quota_done)"
                ));
            }
        };
        if !out.contains(&k) {
            out.push(k);
        }
    }
    if out.is_empty() {
        return Err("at least one event kind must be passed via --on".into());
    }
    Ok(out)
}

pub fn parse_talent_allocs(s: &str) -> Result<Vec<TalentAllocation>, String> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        let (id, r_str) = t
            .split_once(':')
            .ok_or_else(|| format!("invalid talent pair '{t}' (expected talent_id:rank)"))?;
        let rank: u8 = r_str
            .trim()
            .parse()
            .map_err(|_| format!("invalid talent rank '{r_str}'"))?;
        out.push(TalentAllocation {
            talent_id: id.trim().to_string(),
            rank,
        });
    }
    Ok(out)
}

#[derive(Debug, Subcommand)]
pub enum PartyAction {
    /// Query current party snapshot, member positions & 5-effect assignments
    Status,
    /// List open parties on the current map
    List,
    /// Create a new 1..=5 member party (all slots default to Balanced)
    Create {
        #[arg(long, default_value = "free_roam")]
        goal: String,
        #[arg(long, default_value_t = false)]
        auto_approve: bool,
    },
    /// Invite a player by character ID (leader only)
    Invite {
        #[arg(long)]
        char_id: u64,
    },
    /// Accept an incoming party invitation
    Accept {
        #[arg(long)]
        party_id: u64,
    },
    /// Decline an incoming party invitation
    Decline {
        #[arg(long)]
        party_id: u64,
    },
    /// Apply to join an existing party
    Apply {
        #[arg(long)]
        party_id: u64,
    },
    /// Approve or reject a pending application (leader only)
    Approve {
        #[arg(long)]
        char_id: u64,
        #[arg(long, default_value_t = false)]
        reject: bool,
    },
    /// Leave the current party
    Leave,
    /// Kick a member from the party (leader only)
    Kick {
        #[arg(long)]
        char_id: u64,
    },
    /// Transfer leadership to another member (leader only)
    Transfer {
        #[arg(long)]
        char_id: u64,
    },
    /// Disband the entire party (leader only)
    Disband,
    /// Step away ("暂离"): stop following leader while keeping slot
    Away,
    /// Return to following the leader ("归队", auto-transfers across maps if needed)
    Return,
    /// Move a member to any cell `(col 0..5, row 0..3)` (auto-swaps if occupied; leader only)
    SetPos {
        #[arg(long)]
        char_id: u64,
        #[arg(long)]
        col: u8,
        #[arg(long)]
        row: u8,
    },
    /// Assign one of the 5 balanced party effects to a hero member (leader only)
    SetEffect {
        #[arg(long)]
        char_id: u64,
        #[arg(long)]
        effect: String,
    },
    /// Apply the same party effect to all current party members (leader only)
    ApplyAllEffect {
        #[arg(long)]
        effect: String,
    },
    /// Apply a named `5×3` coordinate preset from `party_formation.toml` (leader only)
    ApplyPreset {
        #[arg(long)]
        preset: String,
    },
}

pub fn parse_party_effect(s: &str) -> Result<PartyEffectKind, String> {
    match s.trim().to_lowercase().as_str() {
        "balanced" | "balance" | "均衡" => Ok(PartyEffectKind::Balanced),
        "offense" | "atk" | "输出" => Ok(PartyEffectKind::Offense),
        "damage_reduction" | "dr" | "def" | "减伤" => Ok(PartyEffectKind::DamageReduction),
        "speed" | "spd" | "速度" => Ok(PartyEffectKind::Speed),
        "vitality" | "vit" | "hp" | "血牛" => Ok(PartyEffectKind::Vitality),
        other => Err(format!(
            "unknown party effect '{other}' (use balanced|offense|damage_reduction|speed|vitality)"
        )),
    }
}

pub fn parse_party_goal(s: &str) -> Result<PartyGoalTag, String> {
    match s.trim().to_lowercase().as_str() {
        "free_roam" | "roam" => Ok(PartyGoalTag::FreeRoam),
        "daily_activities" | "daily" => Ok(PartyGoalTag::DailyActivities),
        "five_peaks" => Ok(PartyGoalTag::FivePeaks),
        "star_mansion" => Ok(PartyGoalTag::StarMansion),
        "hexagram_trial" | "hexagram" => Ok(PartyGoalTag::HexagramTrial),
        "guild_war" | "war" => Ok(PartyGoalTag::GuildWar),
        "wild_pvp" | "pvp" => Ok(PartyGoalTag::WildPvp),
        other => Err(format!(
            "unknown party goal '{other}' (use free_roam|daily_activities|five_peaks|star_mansion|hexagram_trial|guild_war|wild_pvp)"
        )),
    }
}
