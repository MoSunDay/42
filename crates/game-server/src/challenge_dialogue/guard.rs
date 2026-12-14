//! Authoritative server-side guards for NPC challenge dialogue offers & star-tier launches.

use game_data::{ChallengeStar, DialogueChallengeKind, GameData, MapCategory};
use shared_proto::GameErrorCode;
use xiantier::{error_code, resolve_and_validate_star, resolve_dialogue_binding};

use crate::party::PartyManager;

/// Standardized `(GameErrorCode, user_message)` rejection tuple for dialogue & launch guards.
pub type DialogueGuardError = (GameErrorCode, String);

/// Resolve display name & PVP flag for either a core world map (`M01..M10`) or expansion map (`B01/B02/L01/...`).
pub fn resolve_map_meta<'a>(data: &'a GameData, map_id: &str) -> Option<(&'a str, bool, Option<MapCategory>, Option<&'a str>)> {
    if let Some(m) = data.map(map_id) {
        return Some((m.name.as_str(), m.is_pvp, None, None));
    }
    if let Some(ex) = data.expansion_map(map_id) {
        return Some((
            ex.name.as_str(),
            ex.is_pvp,
            Some(ex.category),
            Some(ex.binding_key.as_str()),
        ));
    }
    None
}

/// Lookup localized map display name (falling back to raw `map_id`).
pub fn map_display_name<'a>(data: &'a GameData, map_id: &'a str) -> &'a str {
    resolve_map_meta(data, map_id)
        .map(|(name, _, _, _)| name)
        .unwrap_or(map_id)
}

/// Validate a requested `ChallengeStar` against `challenge_tiers.toml` binding bounds.
pub fn validate_selected_star(
    data: &GameData,
    kind: DialogueChallengeKind,
    requested: Option<ChallengeStar>,
) -> Result<ChallengeStar, DialogueGuardError> {
    resolve_and_validate_star(data, kind, requested).map_err(|e| (error_code(&e), e.to_string()))
}

/// Authoritative entry guard verifying:
/// 1. Following party members cannot bypass their leader to open or launch star challenges.
/// 2. Target map exists and satisfies the challenge's PVP-only & allowed-map constraints.
/// 3. Optional Nine Heavens Tower floor lies within `1..=50`.
pub fn validate_dialogue_entry(
    data: &GameData,
    parties: &PartyManager,
    char_id: u64,
    kind: DialogueChallengeKind,
    map_id: &str,
    floor: Option<u8>,
) -> Result<(), DialogueGuardError> {
    if parties.is_active_follower(char_id) {
        return Err((
            GameErrorCode::NotPartyLeader,
            "跟随队伍成员不可越权选择或开启星级挑战，请由队长统一操作".into(),
        ));
    }

    let Some((map_name, is_pvp, exp_cat, binding_key)) = resolve_map_meta(data, map_id) else {
        return Err((
            GameErrorCode::MapNotFound,
            format!("未知地图 '{map_id}'，无法发起星级挑战对话"),
        ));
    };

    if kind == DialogueChallengeKind::NineHeavensTower {
        if let Some(f) = floor {
            if !(1..=50).contains(&f) {
                return Err((
                    GameErrorCode::BadRequest,
                    format!("九重问道塔层数须在 1..=50 之间，收到第 {f} 层"),
                ));
            }
        }
    }

    if kind == DialogueChallengeKind::PetRealmHourlyBoss {
        let is_pet_realm = map_id == "L01" || exp_cat == Some(MapCategory::PetRealm);
        if !is_pet_realm {
            return Err((
                GameErrorCode::BadRequest,
                format!("万灵栖境整点明雷仅可在万灵栖境（L01）发起，当前地图为「{map_name}」"),
            ));
        }
        return Ok(());
    }

    let binding = resolve_dialogue_binding(data, kind).map_err(|e| (error_code(&e), e.to_string()))?;
    if let Some(act) = data.activity(&binding.activity_id) {
        if act.pvp_maps_only && !is_pvp {
            return Err((
                GameErrorCode::ActivityRequiresPvpMap,
                format!("「{}」为高危 PVP 地图专属挑战，安全区「{map_name}」无法开启", act.name),
            ));
        }
        let expected_binding = format!("activity:{}", act.id);
        let allowed_core = act.allowed_maps.iter().any(|m| m == map_id);
        let allowed_domain = binding_key == Some(expected_binding.as_str());
        let allowed_instance_room = match kind {
            DialogueChallengeKind::FivePeaksPurge => exp_cat == Some(MapCategory::DungeonFivePeaks),
            DialogueChallengeKind::TaixuLabyrinth => exp_cat == Some(MapCategory::RoguelikeTaixu),
            DialogueChallengeKind::NineHeavensTower => exp_cat == Some(MapCategory::Tower),
            _ => false,
        };
        if !allowed_core && !allowed_domain && !allowed_instance_room {
            return Err((
                GameErrorCode::BadRequest,
                format!(
                    "「{}」不可在地图「{map_name}({map_id})」开启，请前往允许地图：{}",
                    act.name,
                    act.allowed_maps.join("/")
                ),
            ));
        }
    }

    Ok(())
}

/// Combined authoritative launch guard (`validate_dialogue_entry` + `validate_selected_star`).
pub fn validate_challenge_launch(
    data: &GameData,
    parties: &PartyManager,
    char_id: u64,
    kind: DialogueChallengeKind,
    requested_star: Option<ChallengeStar>,
    map_id: &str,
    floor: Option<u8>,
) -> Result<ChallengeStar, DialogueGuardError> {
    validate_dialogue_entry(data, parties, char_id, kind, map_id, floor)?;
    validate_selected_star(data, kind, requested_star)
}
