//! Pure scoring, natural Chinese human World-shout NLP parser, class coverage planner,
//! deterministic anti-livelock jitter, and strict total-order small-squad merge predicate.

use game_data::ClassId;
use shared_proto::{PartyRecruitCard, PartySnapshot};

use super::{DailyTaskItem, SquadFsmConfig};

/// Structured signal extracted from a free-text Chinese human World chat shout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHumanShout {
    pub is_recruiting: bool,
    pub activity_ids: Vec<String>,
    pub needed_classes: Vec<ClassId>,
    pub missing_slots: Option<u8>,
}

/// Pure parser interpreting natural Chinese MMO World shouts such as
/// `"五岳诛邪 3=2 来济世奶妈"`, `"星宿一条龙 缺1 来封"`, or `"清日常发车 1=4"`.
pub fn parse_human_world_shout(text: &str) -> ParsedHumanShout {
    let mut activity_ids: Vec<String> = Vec::new();
    let push_act = |out: &mut Vec<String>, id: &str| {
        if !out.iter().any(|x| x == id) {
            out.push(id.to_string());
        }
    };

    if text.contains("五岳") || text.contains("诛邪") {
        push_act(&mut activity_ids, "five_peaks_purge");
    }
    if text.contains("星宿") || text.contains("二十八宿") || text.contains("28宿") {
        push_act(&mut activity_ids, "star_mansions");
    }
    if text.contains("六十四卦") || text.contains("64卦") || text.contains("刷卦") {
        push_act(&mut activity_ids, "hexagram_trials");
    }
    if text.contains("问道塔") || text.contains("九重") || text.contains("爬塔") {
        push_act(&mut activity_ids, "nine_heavens_tower");
    }
    if text.contains("太虚") || text.contains("秘境") {
        push_act(&mut activity_ids, "taixu_labyrinth");
    }
    if text.contains("演武") || text.contains("论道") {
        push_act(&mut activity_ids, "dao_sparring");
    }
    if text.contains("护航") || text.contains("灵舟") || text.contains("押镖") {
        push_act(&mut activity_ids, "spirit_convoy");
    }
    if text.contains("一条龙") || text.contains("清日常") || text.contains("日常队") {
        for id in ["five_peaks_purge", "star_mansions", "nine_heavens_tower", "dao_sparring"] {
            push_act(&mut activity_ids, id);
        }
    }

    let mut needed_classes: Vec<ClassId> = Vec::new();
    let push_cls = |out: &mut Vec<ClassId>, c: ClassId| {
        if !out.contains(&c) {
            out.push(c);
        }
    };
    if text.contains("奶") || text.contains("济世") || text.contains("医生") {
        push_cls(&mut needed_classes, ClassId::Jishi);
    }
    if text.contains("封") || text.contains("灵虚") {
        push_cls(&mut needed_classes, ClassId::Lingxu);
    }
    if text.contains("天剑") || text.contains("物理") || text.contains("剑修") {
        push_cls(&mut needed_classes, ClassId::Tianjian);
    }
    if text.contains("玄雷") || text.contains("法系") || text.contains("来法") {
        push_cls(&mut needed_classes, ClassId::Xuanlei);
    }

    let missing_slots = parse_missing_slots(text);
    let recruit_cue = missing_slots.is_some()
        || text.contains("来人")
        || text.contains("来队友")
        || text.contains("缺")
        || text.contains("招募")
        || text.contains("进组")
        || text.contains("发车")
        || text.contains("来奶")
        || text.contains("来封")
        || text.contains("来输出")
        || text.contains("一条龙");

    ParsedHumanShout {
        is_recruiting: recruit_cue && !activity_ids.is_empty(),
        activity_ids,
        needed_classes,
        missing_slots,
    }
}

fn parse_missing_slots(text: &str) -> Option<u8> {
    let bytes = text.as_bytes();
    for i in 1..bytes.len().saturating_sub(1) {
        if bytes[i] == b'='
            && (b'1'..=b'4').contains(&bytes[i - 1])
            && (b'1'..=b'4').contains(&bytes[i + 1])
        {
            return Some(bytes[i + 1] - b'0');
        }
    }
    for (pat, slots) in [("缺1", 1), ("缺2", 2), ("缺3", 3), ("缺4", 4), ("Q1", 1), ("Q2", 2)] {
        if text.contains(pat) {
            return Some(slots);
        }
    }
    None
}

/// Pure compatibility scorer for a structured `PartyRecruitCard`.
#[allow(clippy::too_many_arguments)]
pub fn score_recruit_card(
    card: &PartyRecruitCard,
    self_char_id: u64,
    self_class: ClassId,
    queue: &[DailyTaskItem],
    rejected_party_ids: &[u64],
    is_human_leader: bool,
    cfg: &SquadFsmConfig,
    now_ms: i64,
) -> Option<i32> {
    if card.leader_char_id == self_char_id
        || card.current_size >= card.max_size
        || card.expires_at_ms <= now_ms
        || rejected_party_ids.contains(&card.party_id)
    {
        return None;
    }

    let overlap_count = card
        .activity_ids
        .iter()
        .filter(|aid| queue.iter().any(|t| t.activity_id == **aid && t.remaining > 0))
        .count();
    if overlap_count == 0 {
        return None;
    }

    let mut score: i32 = (overlap_count as i32) * 30;
    if card.needed_classes.is_empty() {
        score += 5;
    } else if card.needed_classes.contains(&self_class) {
        score += 20;
    } else {
        score -= 4;
    }

    score += i32::from(card.current_size) * 12;
    if card.auto_approve {
        score += 10;
    }
    if is_human_leader {
        score += cfg.human_priority_bonus;
    }
    Some(score)
}

/// Pure balanced 4-sect coverage planner: healer -> control -> physical/spell DPS.
pub fn compute_needed_classes(members: &[(u64, ClassId)]) -> Vec<ClassId> {
    let has = |c: ClassId| members.iter().any(|(_, mc)| *mc == c);
    [ClassId::Jishi, ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei]
        .into_iter()
        .filter(|c| !has(*c))
        .collect()
}

/// Pure SplitMix64 hash providing deterministic symmetry-breaking without RNG state.
pub fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Deterministic anti-livelock leader election delay (`ms`).
pub fn deterministic_leader_jitter_ms(
    char_id: u64,
    epoch: u32,
    max_jitter_ms: i64,
    max_leader_ratio: f32,
) -> i64 {
    let clamped_max = max_jitter_ms.max(400);
    let h = splitmix64(char_id ^ (u64::from(epoch).wrapping_mul(0x517c_c1b7_2722_0a95)));
    let bucket_pct = (h % 100) as f32 / 100.0;
    let ratio = max_leader_ratio.clamp(0.05, 1.0);
    let spread = ((h >> 16) % (clamped_max as u64 / 2).max(1)) as i64;
    if bucket_pct < ratio {
        200 + spread
    } else {
        (clamped_max / 2) + 400 + spread
    }
}

/// Strict total-order anti-livelock small-squad merge predicate:
/// `(current_size DESC, party_id ASC)` guarantees two leaders NEVER both disband!
pub fn should_merge_into_other_squad(
    my_party: &PartySnapshot,
    other: &PartyRecruitCard,
    my_queue: &[DailyTaskItem],
    now_ms: i64,
) -> bool {
    if other.party_id == my_party.party_id || other.expires_at_ms <= now_ms {
        return false;
    }
    let my_size = my_party.members.len() as u8;
    if my_size == 0 || my_size > 2 || my_size.saturating_add(other.current_size) > other.max_size {
        return false;
    }
    let has_overlap = other
        .activity_ids
        .iter()
        .any(|aid| my_queue.iter().any(|t| t.activity_id == *aid && t.remaining > 0));
    if !has_overlap {
        return false;
    }
    other.current_size > my_size
        || (other.current_size == my_size && other.party_id < my_party.party_id)
}
