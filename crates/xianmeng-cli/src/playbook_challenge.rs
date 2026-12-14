//! Pure XianTier star-resolution & `StartChallenge` packet builders for `xianmeng auto` playbooks.

use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::{ChallengeTierCommand, CharSnapshot, ClientMsg};

use crate::cli_challenge::resolve_star_arg;

/// Resolve the effective `ChallengeStar` for an automated playbook (`--star` override or loadout recommendation).
pub fn resolve_playbook_star(
    star_arg: Option<&str>,
    char_snap: Option<&CharSnapshot>,
) -> Result<ChallengeStar, String> {
    match resolve_star_arg(star_arg, char_snap)? {
        Some(star) => Ok(star),
        None => Ok(ChallengeStar::Star4Bing),
    }
}

/// Build an authoritative `ClientMsg::ChallengeTier(StartChallenge)` packet for playbook execution.
pub fn build_playbook_start_challenge(
    kind: DialogueChallengeKind,
    star: ChallengeStar,
    map_id: &str,
    spawn_id: Option<u64>,
    floor: Option<u8>,
) -> ClientMsg {
    ClientMsg::ChallengeTier(ChallengeTierCommand::StartChallenge {
        kind,
        star: Some(star),
        map_id: map_id.to_string(),
        spawn_id,
        floor,
        interactive: false,
    })
}

/// Format compact star tag (`"1★ 戊-"` .. `"7★ 甲+"`) for playbook JSON outputs.
pub fn format_star_tag(star: ChallengeStar) -> String {
    format!("{}★ {}", star.as_u8(), star.zh_badge())
}
