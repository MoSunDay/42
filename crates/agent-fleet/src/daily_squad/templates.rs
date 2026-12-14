//! Natural Chinese Xianxia World recruitment shout & party-notice template renderer.

use game_data::ClassId;
use shared_proto::MAX_CHAT_MESSAGE_CHARS;

pub fn activity_zh_name(activity_id: &str) -> &'static str {
    match activity_id {
        "five_peaks_purge" => "五岳诛邪",
        "star_mansions" => "二十八宿",
        "hexagram_trials" => "六十四卦",
        "nine_heavens_tower" => "九重问道塔",
        "taixu_labyrinth" => "太虚秘境",
        "dao_sparring" => "论道演武",
        "spirit_convoy" => "灵舟护航",
        _ => "仙盟日常",
    }
}

fn class_zh_role(class_id: ClassId) -> &'static str {
    match class_id {
        ClassId::Jishi => "济世奶",
        ClassId::Lingxu => "灵虚封",
        ClassId::Tianjian => "天剑物理",
        ClassId::Xuanlei => "玄雷法系",
    }
}

/// Pure function rendering a varied natural Chinese World recruitment message (`<= 120` chars).
pub fn render_world_recruit_shout(
    leader_name: &str,
    leader_class: ClassId,
    activity_ids: &[String],
    needed_classes: &[ClassId],
    current_size: u8,
    max_size: u8,
    seq: u32,
) -> String {
    let missing = max_size.saturating_sub(current_size).max(1);
    let act_summary = if activity_ids.is_empty() {
        "日常一条龙".to_string()
    } else if activity_ids.len() >= 3 {
        format!(
            "{}+{}等{}项一条龙",
            activity_zh_name(&activity_ids[0]),
            activity_zh_name(&activity_ids[1]),
            activity_ids.len()
        )
    } else {
        activity_ids.iter().map(|id| activity_zh_name(id)).collect::<Vec<_>>().join("+")
    };

    let need_hint = if needed_classes.is_empty() {
        "职业不限".to_string()
    } else {
        let labels: Vec<&str> = needed_classes.iter().take(2).map(|c| class_zh_role(*c)).collect();
        format!("急缺{}", labels.join("/"))
    };

    let variant = (seq as usize + leader_class as usize) % 6;
    let raw = match variant {
        0 => format!("【{act_summary}】{current_size}={missing}，{need_hint}，点招募卡秒进发车！"),
        1 => format!("{act_summary}清日常 {current_size}={missing}，{need_hint}，不挂机速通~"),
        2 => format!("仙友结伴！{act_summary} {current_size}={missing}，{need_hint}，自动入队即刻开打"),
        3 => format!("{leader_name}开组{act_summary} {current_size}={missing}，{need_hint}，稳阵速清！"),
        4 => format!("日常速车：{act_summary} {current_size}={missing}（{need_hint}），来活人/道友共修"),
        _ => format!("{act_summary}差{missing}人满编，{need_hint}，点击进组直接开荒！"),
    };

    truncate_chars(&raw, MAX_CHAT_MESSAGE_CHARS)
}

pub fn render_party_notice(kind: &str, detail: &str) -> String {
    let raw = match kind {
        "depart" => format!("队伍已整编完毕，阵法就绪，出发前往【{detail}】！"),
        "rerecruit" => format!("有道友离队/掉线，正在世界频道补招队友继续【{detail}】~"),
        "handover" => format!("已接管队长指挥，阵法已校准，继续推进【{detail}】！"),
        "done" => "今日规划日常已全部圆满完成，多谢诸位道友同行！".to_string(),
        _ => detail.to_string(),
    };
    truncate_chars(&raw, MAX_CHAT_MESSAGE_CHARS)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    s.chars().take(max_chars).collect()
}
