//! Pure-functional unit & 20-agent zero-livelock simulation tests for `agent_fleet::daily_squad`.

use std::collections::BTreeMap;

use agent_fleet::daily_squad::{
    build_daily_queue, compile_formation_for_members, parse_human_world_shout, score_recruit_card,
    step, DailySquadPhase, DailySquadState, SquadAction, SquadEvent, SquadFsmConfig,
    SquadMetricEvent, SquadRole,
};
use game_data::{ClassId, FormationPos, GameData, PartyEffectKind};
use shared_proto::{
    DailyQuotaEntry, GameErrorCode, PartyGoalTag, PartyMemberStatus, PartyMemberView,
    PartyRecruitCard, PartySnapshot,
};

fn full_quotas() -> Vec<DailyQuotaEntry> {
    [
        ("five_peaks_purge", 1),
        ("star_mansions", 3),
        ("hexagram_trials", 2),
        ("nine_heavens_tower", 10),
        ("dao_sparring", 2),
        ("taixu_labyrinth", 1),
    ]
    .into_iter()
    .map(|(id, lim)| DailyQuotaEntry {
        activity_id: id.into(),
        used_today: 0,
        daily_limit: lim,
        banked_charges: 0,
    })
    .collect()
}

fn make_member(cid: u64, cls: ClassId, status: PartyMemberStatus) -> PartyMemberView {
    PartyMemberView {
        char_id: cid,
        slot_idx: 0,
        name: format!("道友{cid}"),
        class_id: cls,
        hero_asset_id: "hero_tianjian".into(),
        guild_id: None,
        guild_name: None,
        map_id: "M01".into(),
        pos_x: 10,
        pos_y: 10,
        status,
        formation_pos: FormationPos::default_for_slot(0),
        effect: PartyEffectKind::Balanced,
        in_battle: false,
                is_npc: false,
                npc_id: None,
                rating_label: String::new(),
                pet_name: None,
                pet_archetype_id: None,
                affinity: 0,
    }
}

#[test]
fn quota_queue_orders_team_before_solo_and_respects_pvp_flag() {
    let data = GameData::load_embedded().unwrap();
    let cfg = SquadFsmConfig::default();
    let q = build_daily_queue(&full_quotas(), &data, &cfg);
    assert_eq!(q[0].activity_id, "five_peaks_purge");
    assert!(!q.iter().any(|t| t.activity_id == "hexagram_trials"));

    let mut pvp_cfg = cfg;
    pvp_cfg.include_pvp_activities = true;
    let q_pvp = build_daily_queue(&full_quotas(), &data, &pvp_cfg);
    assert_eq!(q_pvp[0].activity_id, "five_peaks_purge");
    assert_eq!(q_pvp[1].activity_id, "hexagram_trials");
}

#[test]
fn human_chinese_world_shout_nlp_parses_activities_slots_and_classes() {
    let p1 = parse_human_world_shout("五岳诛邪 3=2 来济世奶妈和灵虚封！");
    assert!(p1.is_recruiting);
    assert_eq!(p1.activity_ids, vec!["five_peaks_purge"]);
    assert_eq!(p1.missing_slots, Some(2));
    assert!(p1.needed_classes.contains(&ClassId::Jishi));
    assert!(p1.needed_classes.contains(&ClassId::Lingxu));

    let p2 = parse_human_world_shout("日常一条龙 缺1 来物理天剑");
    assert!(p2.is_recruiting);
    assert!(p2.activity_ids.contains(&"five_peaks_purge".to_string()));
    assert!(p2.activity_ids.contains(&"star_mansions".to_string()));
    assert_eq!(p2.missing_slots, Some(1));
    assert_eq!(p2.needed_classes, vec![ClassId::Tianjian]);

    assert!(!parse_human_world_shout("今天长安城风景真不错").is_recruiting);
}

#[test]
fn recruit_card_scoring_prefers_human_leaders_needed_classes_and_fuller_squads() {
    let data = GameData::load_embedded().unwrap();
    let cfg = SquadFsmConfig::default();
    let queue = build_daily_queue(&full_quotas(), &data, &cfg);

    let agent_card = PartyRecruitCard {
        party_id: 10,
        leader_char_id: 100,
        leader_name: "AI队长".into(),
        leader_class: ClassId::Tianjian,
        map_id: "M01".into(),
        goal_tag: PartyGoalTag::FivePeaks,
        activity_ids: vec!["five_peaks_purge".into(), "star_mansions".into()],
        needed_classes: vec![ClassId::Jishi],
        min_members: 3,
        current_size: 2,
        max_size: 5,
        auto_approve: true,
        expires_at_ms: 500_000,
    };
    let human_card = PartyRecruitCard { party_id: 11, leader_char_id: 999, ..agent_card.clone() };

    let s_agent = score_recruit_card(&agent_card, 200, ClassId::Jishi, &queue, &[], false, &cfg, 1_000).unwrap();
    let s_human = score_recruit_card(&human_card, 200, ClassId::Jishi, &queue, &[], true, &cfg, 1_000).unwrap();
    assert_eq!(s_human - s_agent, cfg.human_priority_bonus);
    assert!(score_recruit_card(&agent_card, 200, ClassId::Jishi, &queue, &[10], false, &cfg, 1_000).is_none());
}

fn apply_member_join(
    parties: &mut BTreeMap<u64, PartySnapshot>,
    recruits: &mut BTreeMap<u64, PartyRecruitCard>,
    dirty: &mut Vec<u64>,
    party_id: u64,
    cid: u64,
    cls: ClassId,
) {
    if let Some(p) = parties.get_mut(&party_id) {
        if p.members.len() < 5 && !p.members.iter().any(|m| m.char_id == cid) {
            p.members.push(make_member(cid, cls, PartyMemberStatus::Following));
            if let Some(rc) = recruits.get_mut(&party_id) {
                rc.current_size = p.members.len() as u8;
            }
            dirty.push(party_id);
        }
    }
}

#[test]
fn twenty_agent_pure_simulation_converges_into_four_squads_with_zero_livelock() {
    let data = GameData::load_embedded().unwrap();
    let cfg = SquadFsmConfig::default();
    let classes = [ClassId::Lingxu, ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi];
    let all_cids: Vec<u64> = (1..=20).collect();

    let mut agents: BTreeMap<u64, DailySquadState> = all_cids
        .iter()
        .map(|&cid| (cid, DailySquadState::new(cid, format!("修仙{cid}"), classes[(cid as usize - 1) % 4], "M01")))
        .collect();

    let mut next_pid: u64 = 1;
    let mut parties: BTreeMap<u64, PartySnapshot> = BTreeMap::new();
    let mut recruits: BTreeMap<u64, PartyRecruitCard> = BTreeMap::new();
    let mut formations_compiled = 0usize;

    for &cid in &all_cids {
        let st = agents.remove(&cid).unwrap();
        let (st, _) = step(st, SquadEvent::Start { now_ms: 0 }, &cfg, &data);
        let (st, _) = step(st, SquadEvent::QuotaSnapshot { quotas: full_quotas(), current_map: "M01".into(), now_ms: 0 }, &cfg, &data);
        agents.insert(cid, st);
    }

    for step_idx in 1..=160 {
        let now_ms = step_idx * 250;
        let mut broadcasts: Vec<(u64, PartyRecruitCard)> = Vec::new();
        let mut dirty: Vec<u64> = Vec::new();

        for &cid in &all_cids {
            let st = agents.remove(&cid).unwrap();
            let (st, actions) = step(st, SquadEvent::Tick { now_ms }, &cfg, &data);
            agents.insert(cid, st);
            for act in actions {
                match act {
                    SquadAction::QueryGlobalRecruits { .. } => {
                        let list: Vec<PartyRecruitCard> = recruits.values().cloned().collect();
                        let st = agents.remove(&cid).unwrap();
                        let (st, sub) = step(st, SquadEvent::GlobalRecruitsReceived { recruits: list, known_agent_char_ids: all_cids.clone(), now_ms }, &cfg, &data);
                        let cls = st.class_id;
                        agents.insert(cid, st);
                        for sa in sub {
                            match sa {
                                SquadAction::DisbandParty => {
                                    if let Some(pid) = parties.iter().find(|(_, p)| p.leader_char_id == cid).map(|(&k, _)| k) {
                                        parties.remove(&pid);
                                        recruits.remove(&pid);
                                    }
                                }
                                SquadAction::LeaveParty => {
                                    for (pid, p) in parties.iter_mut() {
                                        p.members.retain(|m| m.char_id != cid);
                                        dirty.push(*pid);
                                    }
                                }
                                SquadAction::ApplyToParty { party_id } => {
                                    apply_member_join(&mut parties, &mut recruits, &mut dirty, party_id, cid, cls);
                                }
                                _ => {}
                            }
                        }
                    }
                    SquadAction::CreateParty { goal_tag, auto_approve } => {
                        let pid = next_pid;
                        next_pid += 1;
                        let snap = PartySnapshot {
                            party_id: pid,
                            leader_char_id: cid,
                            goal_tag,
                            auto_approve,
                            in_battle: false,
                            members: vec![make_member(cid, agents[&cid].class_id, PartyMemberStatus::Leader)],
                            pending_applications: Vec::new(),
                        };
                        parties.insert(pid, snap);
                        dirty.push(pid);
                    }
                    SquadAction::PostWorldRecruit { activity_ids, needed_classes, min_members, .. } => {
                        if let Some(p) = parties.values().find(|p| p.leader_char_id == cid) {
                            let card = PartyRecruitCard {
                                party_id: p.party_id, leader_char_id: cid,
                                leader_name: agents[&cid].name.clone(), leader_class: agents[&cid].class_id,
                                map_id: "M01".into(), goal_tag: p.goal_tag,
                                activity_ids, needed_classes, min_members,
                                current_size: p.members.len() as u8, max_size: 5,
                                auto_approve: p.auto_approve, expires_at_ms: now_ms + 180_000,
                            };
                            recruits.insert(p.party_id, card.clone());
                            broadcasts.push((cid, card));
                        }
                    }
                    SquadAction::ConfigureFormation { preset_id, goal_tag, members } => {
                        assert!(compile_formation_for_members(&data, &preset_id, goal_tag, &members).len() >= 2);
                        formations_compiled += 1;
                    }
                    SquadAction::DisbandParty => {
                        if let Some(pid) = parties.iter().find(|(_, p)| p.leader_char_id == cid).map(|(&k, _)| k) {
                            parties.remove(&pid);
                            recruits.remove(&pid);
                        }
                    }
                    _ => {}
                }
            }
        }

        for (sender, card) in broadcasts {
            for &cid in &all_cids {
                let st = agents.remove(&cid).unwrap();
                let (st, sub) = step(st, SquadEvent::WorldChatReceived {
                    sender_char_id: sender, sender_name: card.leader_name.clone(),
                    sender_class: card.leader_class, message: String::new(),
                    recruit_card: Some(card.clone()), is_known_agent: true, now_ms,
                }, &cfg, &data);
                let cls = st.class_id;
                agents.insert(cid, st);
                for sa in sub {
                    match sa {
                        SquadAction::DisbandParty => {
                            if let Some(pid) = parties.iter().find(|(_, p)| p.leader_char_id == cid).map(|(&k, _)| k) {
                                parties.remove(&pid);
                                recruits.remove(&pid);
                            }
                        }
                        SquadAction::LeaveParty => {
                            for (pid, p) in parties.iter_mut() {
                                p.members.retain(|m| m.char_id != cid);
                                dirty.push(*pid);
                            }
                        }
                        SquadAction::ApplyToParty { party_id } => {
                            apply_member_join(&mut parties, &mut recruits, &mut dirty, party_id, cid, cls);
                        }
                        _ => {}
                    }
                }
            }
        }

        dirty.sort_unstable();
        dirty.dedup();
        for pid in dirty {
            if let Some(snap) = parties.get(&pid).cloned() {
                for cid in snap.members.iter().map(|m| m.char_id).collect::<Vec<_>>() {
                    let st = agents.remove(&cid).unwrap();
                    let (st, sub) = step(st, SquadEvent::PartyUpdated { snapshot: Some(snap.clone()), known_agent_char_ids: all_cids.clone(), now_ms }, &cfg, &data);
                    agents.insert(cid, st);
                    for sa in sub {
                        match sa {
                            SquadAction::PostWorldRecruit { activity_ids, needed_classes, min_members, .. } => {
                                recruits.insert(snap.party_id, PartyRecruitCard {
                                    party_id: snap.party_id, leader_char_id: cid,
                                    leader_name: agents[&cid].name.clone(), leader_class: agents[&cid].class_id,
                                    map_id: "M01".into(), goal_tag: snap.goal_tag,
                                    activity_ids, needed_classes, min_members,
                                    current_size: snap.members.len() as u8, max_size: 5,
                                    auto_approve: snap.auto_approve, expires_at_ms: now_ms + 180_000,
                                });
                            }
                            SquadAction::ConfigureFormation { preset_id, goal_tag, members } => {
                                assert!(compile_formation_for_members(&data, &preset_id, goal_tag, &members).len() >= 2);
                                formations_compiled += 1;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    let full_squads = parties.values().filter(|p| p.members.len() == 5).count();
    let executing_leaders = agents.values().filter(|a| a.phase == DailySquadPhase::ExecutingQueue && a.role == SquadRole::Leader).count();
    assert_eq!(full_squads, 4, "20 agents must converge into 4 full 5-player squads (sizes={:?})", parties.values().map(|p| p.members.len()).collect::<Vec<_>>());
    assert_eq!(executing_leaders, 4);
    assert!(formations_compiled >= 4);
}

#[test]
fn timeout_solo_fallback_leader_handover_offline_kick_and_circuit_breaker() {
    let data = GameData::load_embedded().unwrap();
    let cfg = SquadFsmConfig::default();

    // 1. Lone agent times out -> SoloFallback
    let st = DailySquadState::new(1, "独行剑修", ClassId::Tianjian, "M01");
    let (st, _) = step(st, SquadEvent::Start { now_ms: 0 }, &cfg, &data);
    let (st, _) = step(st, SquadEvent::QuotaSnapshot { quotas: full_quotas(), current_map: "M01".into(), now_ms: 0 }, &cfg, &data);
    let (st, _) = step(st, SquadEvent::Tick { now_ms: 10_000 }, &cfg, &data);
    let solo_snap = PartySnapshot {
        party_id: 77, leader_char_id: 1, goal_tag: PartyGoalTag::FivePeaks, auto_approve: true,
        in_battle: false, members: vec![make_member(1, ClassId::Tianjian, PartyMemberStatus::Leader)],
        pending_applications: Vec::new(),
    };
    let (st, _) = step(st, SquadEvent::PartyUpdated { snapshot: Some(solo_snap), known_agent_char_ids: vec![1], now_ms: 10_100 }, &cfg, &data);
    let (st, acts) = step(st, SquadEvent::Tick { now_ms: 60_000 }, &cfg, &data);
    assert_eq!(st.phase, DailySquadPhase::SoloFallback);
    assert!(acts.iter().any(|a| matches!(a, SquadAction::EmitMetric(SquadMetricEvent::SoloFallbackTriggered))));
    assert!(acts.iter().any(|a| matches!(a, SquadAction::LaunchActivity { .. })));

    // 2. Member promoted to Leader triggers LeaderHandover + kicks stale Offline member
    let m = DailySquadState::new(2, "济世二号", ClassId::Jishi, "M01");
    let (m, _) = step(m, SquadEvent::Start { now_ms: 0 }, &cfg, &data);
    let (m, _) = step(m, SquadEvent::QuotaSnapshot { quotas: full_quotas(), current_map: "M01".into(), now_ms: 0 }, &cfg, &data);
    let joined = PartySnapshot {
        party_id: 88, leader_char_id: 1, goal_tag: PartyGoalTag::FivePeaks, auto_approve: true, in_battle: false,
        members: vec![
            make_member(1, ClassId::Tianjian, PartyMemberStatus::Leader),
            make_member(2, ClassId::Jishi, PartyMemberStatus::Following),
            make_member(3, ClassId::Xuanlei, PartyMemberStatus::Following),
        ],
        pending_applications: Vec::new(),
    };
    let (m, _) = step(m, SquadEvent::PartyUpdated { snapshot: Some(joined), known_agent_char_ids: vec![1, 2, 3], now_ms: 1_000 }, &cfg, &data);
    assert_eq!(m.role, SquadRole::Member);

    let handover = PartySnapshot {
        party_id: 88, leader_char_id: 2, goal_tag: PartyGoalTag::FivePeaks, auto_approve: true, in_battle: false,
        members: vec![
            make_member(2, ClassId::Jishi, PartyMemberStatus::Leader),
            make_member(3, ClassId::Xuanlei, PartyMemberStatus::Offline),
        ],
        pending_applications: Vec::new(),
    };
    let (m, acts) = step(m, SquadEvent::PartyUpdated { snapshot: Some(handover), known_agent_char_ids: vec![2, 3], now_ms: 5_000 }, &cfg, &data);
    assert_eq!(m.role, SquadRole::Leader);
    assert!(acts.iter().any(|a| matches!(a, SquadAction::EmitMetric(SquadMetricEvent::LeaderHandover))));
    let (_, kick_acts) = step(m, SquadEvent::Tick { now_ms: 20_000 }, &cfg, &data);
    assert!(kick_acts.iter().any(|a| matches!(a, SquadAction::KickMember { char_id: 3 })));

    // 3. Error circuit breaker skips exhausted activity
    let prev_len = st.planned_queue.len();
    let (st_done, _) = step(st, SquadEvent::ServerRejected { code: GameErrorCode::DailyQuotaExhausted, message: "done".into(), now_ms: 61_000 }, &cfg, &data);
    assert!(st_done.planned_queue.len() < prev_len);
}
