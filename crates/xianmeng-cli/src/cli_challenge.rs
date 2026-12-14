//! CLI subcommands & pure parsers for XianTier NPC dialogue star challenges (`1★ 戊-` .. `7★ 甲+`).

use clap::Subcommand;
use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::CharSnapshot;

/// Unified NPC dialogue challenge inspection & launch commands (`xianmeng challenge ...`).
#[derive(Debug, Subcommand)]
pub enum ChallengeAction {
    /// Open any challenge NPC dialogue and return authoritative `1★ 戊-` .. `7★ 甲+` offer & reward multipliers
    Offer {
        /// Challenge kind (`star_mansion|hexagram_trial|five_peaks_purge|taixu_labyrinth|nine_heavens_tower|dao_sparring|pet_realm_hourly_boss`)
        #[arg(long)]
        kind: String,
        /// Target map ID (defaults to legal map for `kind`, e.g. `M01` / `M05` / `M06` / `M11`)
        #[arg(long)]
        map: Option<String>,
        /// Optional world spawn ID (for Star Mansion / Hexagram Trial / Pet Realm)
        #[arg(long)]
        spawn_id: Option<u64>,
        /// Optional floor number (1..=50 for Nine Heavens Tower)
        #[arg(long)]
        floor: Option<u8>,
    },
    /// Launch any registered dialogue challenge with optional explicit `--star` (auto-recommended by combat power if omitted)
    Start {
        /// Challenge kind (`star_mansion|hexagram_trial|five_peaks_purge|taixu_labyrinth|nine_heavens_tower|dao_sparring|pet_realm_hourly_boss`)
        #[arg(long)]
        kind: String,
        /// Optional star tier (`1..7|wu-|wu|ding|bing|yi|jia|jia+|戊-|戊|丁|丙|乙|甲|甲+`)
        #[arg(long)]
        star: Option<String>,
        /// Target map ID (defaults to legal map for `kind`)
        #[arg(long)]
        map: Option<String>,
        /// Optional world spawn ID
        #[arg(long)]
        spawn_id: Option<u64>,
        /// Optional floor number (for Nine Heavens Tower)
        #[arg(long)]
        floor: Option<u8>,
        /// Launch live interactive turn-based battle (`false` runs instant/instance progression)
        #[arg(long, default_value_t = false)]
        interactive: bool,
    },
    /// Query character's persisted highest-cleared star & first-clear milestone masks across all 7 challenge kinds
    Records,
}

/// Pure parser accepting numeric (`1..7`), star glyphs (`1★..7★`), ASCII (`wu-..jia+`), and Chinese (`戊-..甲+`).
pub fn parse_challenge_star(raw: &str) -> Result<ChallengeStar, String> {
    let norm = raw.trim().to_ascii_lowercase().replace(['★', '☆', ' '], "");
    match norm.as_str() {
        "1" | "wu-" | "wu_minus" | "wuminus" | "戊-" | "1星" => Ok(ChallengeStar::Star1WuMinus),
        "2" | "wu" | "戊" | "2星" => Ok(ChallengeStar::Star2Wu),
        "3" | "ding" | "丁" | "3星" => Ok(ChallengeStar::Star3Ding),
        "4" | "bing" | "丙" | "4星" => Ok(ChallengeStar::Star4Bing),
        "5" | "yi" | "乙" | "5星" => Ok(ChallengeStar::Star5Yi),
        "6" | "jia" | "甲" | "6星" => Ok(ChallengeStar::Star6Jia),
        "7" | "jia+" | "jia_plus" | "jiaplus" | "甲+" | "7星" => Ok(ChallengeStar::Star7JiaPlus),
        other => Err(format!(
            "invalid --star '{other}' (expected 1..7 | wu- | wu | ding | bing | yi | jia | jia+ | 戊-..甲+)"
        )),
    }
}

/// Pure parser mapping CLI string aliases to canonical `DialogueChallengeKind`.
pub fn parse_challenge_kind(raw: &str) -> Result<DialogueChallengeKind, String> {
    let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
    match norm.as_str() {
        "star_mansion" | "star_mansions" | "star" | "二十八宿" => {
            Ok(DialogueChallengeKind::StarMansion)
        }
        "hexagram_trial" | "hexagram_trials" | "hexagram" | "六十四卦" => {
            Ok(DialogueChallengeKind::HexagramTrial)
        }
        "five_peaks" | "five_peaks_purge" | "五岳诛邪" => {
            Ok(DialogueChallengeKind::FivePeaksPurge)
        }
        "taixu" | "taixu_labyrinth" | "太虚秘境" => Ok(DialogueChallengeKind::TaixuLabyrinth),
        "tower" | "nine_heavens_tower" | "九重问道塔" => {
            Ok(DialogueChallengeKind::NineHeavensTower)
        }
        "spar" | "dao_sparring" | "论道演武" => Ok(DialogueChallengeKind::DaoSparring),
        "pet_realm" | "pet_realm_spawn" | "pet_realm_hourly_boss" | "万灵栖境" => {
            Ok(DialogueChallengeKind::PetRealmHourlyBoss)
        }
        other => Err(format!(
            "unknown challenge kind '{other}' (use star_mansion|hexagram_trial|five_peaks_purge|taixu_labyrinth|nine_heavens_tower|dao_sparring|pet_realm_hourly_boss)"
        )),
    }
}

/// Default canonical map ID for each dialogue challenge kind.
pub fn default_map_for_kind(kind: DialogueChallengeKind) -> &'static str {
    match kind {
        DialogueChallengeKind::StarMansion => "M02",
        DialogueChallengeKind::HexagramTrial => "M06",
        DialogueChallengeKind::PetRealmHourlyBoss => "M11",
        DialogueChallengeKind::FivePeaksPurge
        | DialogueChallengeKind::TaixuLabyrinth
        | DialogueChallengeKind::NineHeavensTower
        | DialogueChallengeKind::DaoSparring => "M01",
    }
}

/// Resolve optional CLI `--star` argument; falls back to `xiantier::recommend_star_for_char` when snapshot is known.
pub fn resolve_star_arg(
    star_arg: Option<&str>,
    char_snap: Option<&CharSnapshot>,
) -> Result<Option<ChallengeStar>, String> {
    if let Some(raw) = star_arg {
        return parse_challenge_star(raw).map(Some);
    }
    Ok(char_snap.map(xiantier::recommend_star_for_char))
}
