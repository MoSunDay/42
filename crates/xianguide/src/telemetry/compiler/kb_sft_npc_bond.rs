//! Rule-KB and CoT/CLI SFT emitters for XianBond (63 Humanized NPCs, daily 10-NPC social cap,
//! zero-loss random PK duels, 6-stage affinity & party-invite curve) and redesigned Daily Hub
//! click-to-auto-navigate guidance. Zero IO, pure functions, zero PII.

use std::collections::BTreeSet;

use game_data::GameData;

use crate::telemetry::compiler::{make_card, make_sample};
use crate::telemetry::rule_kb_export::{GuideReasoningSample, TypedRuleCard};

/// Emit DynaReason `TypedRuleCard`s grounded in `data.npcs` (63 NPCs) and `data.daily_guides` (7 dailies).
pub fn emit_npc_bond_and_daily_nav_rules(
    data: &GameData,
    fp: &str,
    out: &mut Vec<TypedRuleCard>,
) {
    let total_npcs = data.npcs.npcs.len();
    let safe_maps: BTreeSet<&str> = data.npcs.npcs.iter().map(|n| n.map_id.as_str()).collect();
    let daily_guide_cnt = data.daily_guides.guides.len();

    out.push(make_card(
        "kb:npc_bond:daily_10_talk_and_zero_loss_pk".into(),
        fp,
        "ch6",
        "ch6_03_npc_bond_and_event",
        "npc_bond",
        "全服拟人化 NPC 每日 10 人结交与免损切磋 PK".into(),
        "enforces_social_quota_and_zero_loss_pk",
        format!(
            "total_npcs={total_npcs},safe_maps={},daily_distinct_talk_limit=10,repeat_same_npc_cost=0,legacy_services_unlimited=true,pk_zero_durability_charge_quota_loss=true",
            safe_maps.len()
        ),
        Some("reset_tz == Asia/Shanghai 00:00".into()),
        Some("daily_limit=10,talk_base=+15,pk_win=+35,pk_loss=+18,pk_decline=+2".into()),
    ));

    out.push(make_card(
        "kb:npc_bond:affinity_6_stages_and_invite_curve".into(),
        fp,
        "ch6",
        "ch6_04_npc_gift_and_party_invite",
        "npc_bond",
        "NPC 六阶友好度、奉茶赠礼与邀队概率曲线".into(),
        "governs_party_recruitment_and_pve_companion",
        "stages=[0:萍水相逢,50:初识道友,150:友善相交,300:熟稔同袍,550:知己道侣,800:生死莫逆],below_50=0pct,ge_300=100pct,occupies_slots_1_to_5_with_fixed_pet_and_5x3_formation".into(),
        Some("max_affinity == 1000 && tea_gift_once_per_npc_per_day".into()),
        Some("min_invite=50,guaranteed_invite=300,tea_silver=100,tea_affinity=+24,pve_win_affinity=+8".into()),
    ));

    out.push(make_card(
        "kb:daily_guide:auto_nav_7_activities".into(),
        fp,
        "ch7",
        "ch7_00_daily_hub_and_auto_nav",
        "activity",
        "重塑版日常指引与右侧人物指引点击自动导航".into(),
        "binds_all_dailies_to_safe_zone_guide_npcs",
        format!(
            "daily_guides={daily_guide_cnt},persistent_after_graduation=true,cross_map_enter_plus_astar_jade_beacon_plus_arrival_action=true"
        ),
        Some("click_guide_card_or_daily_hub_auto_nav == true".into()),
        Some(format!("daily_guides_count={daily_guide_cnt}")),
    ));

    for npc in &data.npcs.npcs {
        out.push(make_card(
            format!("kb:npc_bond:npc:{}", npc.id),
            fp,
            "ch6",
            "ch6_03_npc_bond_and_event",
            "npc_bond",
            format!("拟人道友·{}({})", npc.name, npc.id),
            "has_fixed_identity_and_tiangan_alignment",
            format!(
                "map={}({},{}),class={:?},personality={:?},role={:?},fixed_pet={}({}),rating=player_aligned_tiangan",
                npc.map_id,
                npc.pos_x,
                npc.pos_y,
                npc.class_id,
                npc.personality,
                npc.functional_role,
                npc.fixed_pet.pet_name,
                npc.fixed_pet.archetype_id
            ),
            Some(format!("npc_id == {}", npc.id)),
            Some(format!("pos=({},{})", npc.pos_x, npc.pos_y)),
        ));
    }

    for g in &data.daily_guides.guides {
        out.push(make_card(
            format!("kb:daily_guide:{}", g.activity_id),
            fp,
            "ch7",
            "ch7_00_daily_hub_and_auto_nav",
            "daily_guide",
            format!("日常指引·{}", g.activity_id),
            "auto_navigates_to_guide_npc",
            format!(
                "npc={},map={}({},{}),arrival={:?},steps={}",
                g.guide_npc_id,
                g.target_map_id,
                g.target_x,
                g.target_y,
                g.arrival_action,
                g.steps.len()
            ),
            Some(format!("activity_id == {}", g.activity_id)),
            Some(format!("steps={}", g.steps.len())),
        ));
    }
}

/// Emit zero-hallucination CoT + counterfactual + `xianmeng-cli` JSON tool-call SFT samples
/// covering XianBond social/PK/recruitment and Daily Hub Auto-Navigation.
pub fn emit_npc_bond_and_daily_nav_sft(
    data: &GameData,
    fp: &str,
    out: &mut Vec<GuideReasoningSample>,
) {
    let total_npcs = data.npcs.npcs.len();
    let safe_maps: BTreeSet<&str> = data.npcs.npcs.iter().map(|n| n.map_id.as_str()).collect();

    out.push(make_sample(
        "sft:npc_bond:daily_10_quota_vs_legacy_services".into(),
        fp,
        "ch6",
        "ch6_03_npc_bond_and_event",
        format!("XianBond 全服 {total_npcs} 名拟人 NPC 分布于 {} 张安全区，每日结交上限 10 名不同 NPC", safe_maps.len()),
        "每日已与 10 名不同拟人化 NPC 完成结交闲谈后，是否还能再次闲谈同一 NPC 或使用锻造/商店/日常入口？".into(),
        "若还未用完 10 次额度，同日第二次找同一位 NPC 闲谈会重复扣除今日额度吗？".into(),
        "1. 每日 10 人限额（北京时间 0 点重置）仅约束首次触发随机事件的结交对话；2. 同日重复闲谈同一 NPC 返回不扣次；3. 打造、交易行、帮派与 7 大日常等专属职能永不受 10 人结交额度影响。".into(),
        "专属职能与同日重复闲谈均不受 10 人额度限制；仅首次结交第 11 位新 NPC 会被拦截并提示明日再来。".into(),
        Some(r#"{"tool":"xianmeng-cli","cmd":["npc","talk","--npc-id","npc_m01_taishang_elder"]}"#.into()),
    ));

    out.push(make_sample(
        "sft:npc_bond:zero_loss_pk_duel_and_rating_align".into(),
        fp,
        "ch6",
        "ch6_03_npc_bond_and_event",
        "XianBond 拟人化 NPC 切磋 PK 实战与天干五阶评级实时对齐".into(),
        "与安全区 NPC 闲谈触发「突发切磋 (PK)」并选择应战后，NPC 战力如何决定？战败会损耗耐久、法器充能或日常次数吗？".into(),
        "若选择婉拒切磋而非应战，友好度变化与应战胜/败有何区别？".into(),
        "1. NPC 人物与其固定召唤兽按天干五阶评级（戊-至甲+，零数字等级）与玩家当前装备/灵兽星级实时对齐；2. 切磋 PK 全程 0 耐久、0 法器充能、0 日常额度损耗；3. 胜 +35 友好度、败 +18 友好度、婉拒仅 +2 友好度。".into(),
        "NPC 按天干评级与玩家实时对齐且 PK 零战损；胜 +35、败 +18、婉拒 +2 友好度，应战收益远高于婉拒。".into(),
        Some(r#"{"tool":"xianmeng-cli","cmd":["npc","respond","--event-id","1","--choice","1"]}"#.into()),
    ));

    out.push(make_sample(
        "sft:npc_bond:affinity_stages_tea_gift_and_party_invite".into(),
        fp,
        "ch6",
        "ch6_04_npc_gift_and_party_invite",
        "XianBond 六阶友好度、奉茶赠礼与 NPC 携固定灵兽入队参战".into(),
        "如何把一位拟人化 NPC 邀入队伍并带去打 PVE 日常？友好度多少才开始有概率接受、多少必接受？".into(),
        "如果友好度只有 35（萍水相逢），直接点击邀请入队会发生什么？入队后的 NPC 能否调整 5×3 阵位？".into(),
        "1. <50（萍水相逢）邀队率为 0% 必婉拒；2. 每日奉茶赠礼（100 灵石→+24 好感）+ 闲谈/事件可迈过 50（初识道友 35%~55%）与 150（友善相交 60%~88%）；3. 达 300（熟稔同袍）即 100% 必接受，真实占 1..5 槽支持 5×3 阵位并携固定灵兽在 PVE 作战（胜场 +8 好感）。".into(),
        "低于 50 为 0% 婉拒，50~299 随好感递增，>=300 必接受；入队后支持 5×3 自由阵位并携固定灵兽自动参战。".into(),
        Some(r#"{"tool":"xianmeng-cli","cmd":["npc","invite","--npc-id","npc_m01_taishang_elder"]}"#.into()),
    ));

    out.push(make_sample(
        "sft:daily_guide:right_tracker_persistent_auto_nav".into(),
        fp,
        "ch7",
        "ch7_00_daily_hub_and_auto_nav",
        format!("重塑版日常指引（{} 大日常）与右侧常驻人物指引点击自动导航", data.daily_guides.guides.len()),
        "新手毕业或老手跳过新手指引后，右侧人物指引卡片会消失吗？点击日常指引信息会触发什么流程？".into(),
        "当玩家身处青丘灵林 (M02) 而目标日常指引 NPC 在天京仙城 (M01) 时，点击自动导航需要玩家手动切图吗？".into(),
        "1. 毕业或跳过后右侧人物指引自动保留「日常指引」常驻追踪，可在日常总览中一键「固定右侧指引」；2. 点击指引卡片全自动跨图发送 EnterMap 切至目标图、落地 A* 寻路并绘制 2.5D 翡翠光链与八卦信标，到达后自动触发 NPC 弹窗或挑战对话。".into(),
        "右侧日常指引常驻不消失；跨图时自动切图并 A* 寻路光链直达指引 NPC 且自动开启交互，无需手动切图。".into(),
        Some(r#"{"tool":"xianmeng-cli","cmd":["guide","state"]}"#.into()),
    ));

    for npc in &data.npcs.npcs {
        out.push(make_sample(
            format!("sft:npc_bond:npc:{}:profile", npc.id),
            fp,
            "ch6",
            "ch6_03_npc_bond_and_event",
            format!("全服拟人道友档案 · 地图={} 坐标=({},{})", npc.map_id, npc.pos_x, npc.pos_y),
            format!("拟人化道友「{}」({})所在安全区、固定门派与固定召唤兽分别是什么？", npc.name, npc.id),
            format!("若将「{}」友好度提升至 300 熟稔同袍并邀入队伍，他会携哪只固定灵兽并肩作战？", npc.name),
            format!(
                "读取 npcs 字典：id={}，name={}，map={}({},{})，class={:?}，personality={:?}，fixed_pet={}({})，评级按天干五阶与玩家实时对齐。",
                npc.id, npc.name, npc.map_id, npc.pos_x, npc.pos_y, npc.class_id, npc.personality, npc.fixed_pet.pet_name, npc.fixed_pet.archetype_id
            ),
            format!(
                "位于 {} ({},{})，门派 {:?}，固定召唤兽「{}」({})；友好度达 300 必接受入队携该灵兽参战。",
                npc.map_id, npc.pos_x, npc.pos_y, npc.class_id, npc.fixed_pet.pet_name, npc.fixed_pet.archetype_id
            ),
            Some(format!(r#"{{"tool":"xianmeng-cli","cmd":["npc","inspect","--npc-id","{}"]}}"#, npc.id)),
        ));
    }

    for g in &data.daily_guides.guides {
        let npc_name = data
            .npc(&g.guide_npc_id)
            .map(|n| n.name.as_str())
            .unwrap_or(&g.guide_npc_id);
        out.push(make_sample(
            format!("sft:daily_guide:{}:auto_nav", g.activity_id),
            fp,
            "ch7",
            "ch7_00_daily_hub_and_auto_nav",
            format!("日常声明式指引 · {} ({})", g.activity_id, g.tagline),
            format!("日常「{}」的自动导航目标 NPC、安全区坐标与组队建议是什么？", g.activity_id),
            format!("单人做「{}」时能否携带已结交的拟人化 NPC 队友同行？", g.activity_id),
            format!(
                "读取 daily_guides.toml：activity_id={}，guide_npc={}({})，坐标={}({},{})，共 {} 步指引；组队贴士：{}。",
                g.activity_id, npc_name, g.guide_npc_id, g.target_map_id, g.target_x, g.target_y, g.steps.len(), g.party_tip
            ),
            format!(
                "自动导航至 {} ({},{}) 寻访「{}」（{}），可结合高好感拟人化 NPC 队友协战。",
                g.target_map_id, g.target_x, g.target_y, npc_name, g.party_tip
            ),
            Some(format!(r#"{{"tool":"xianmeng-cli","cmd":["npc","inspect","--npc-id","{}"]}}"#, g.guide_npc_id)),
        ));
    }
}
