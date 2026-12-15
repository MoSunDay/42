use std::time::Duration;

use game_data::{ChallengeStar, ClassId, GameData};
use game_server::auth::AuthCharService;
use game_server::db::Database;
use game_server::net::session::{OutboundCommand, SessionManager};
use game_server::npc_bond::NpcBondManager;
use game_server::party::PartyManager;
use game_server::pet_realm::PetRealmManager;
use game_server::pvp::PvpBattleManager;
use game_server::world::WorldManager;
use shared_proto::{BattleSide, NpcBondServerMsg, ServerMsg, TurnCommand};

fn drain_msgs(rx: &mut tokio::sync::mpsc::Receiver<OutboundCommand>) -> Vec<ServerMsg> {
    let mut out = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        if let OutboundCommand::Send(m) = cmd {
            out.push(m);
        }
    }
    out
}

#[test]
fn npc_bond_daily_10_cap_affinity_party_pve_and_pk_duel_e2e() {
    let data = GameData::load_embedded().unwrap();
    let db = Database::open_in_memory().unwrap();
    let world = WorldManager::new(&data, &db).unwrap();
    let sessions = SessionManager::new(Duration::from_secs(60));
    let parties = PartyManager::new();
    let pvp = PvpBattleManager::new();
    let pet_realm = PetRealmManager::new();
    let bond = NpcBondManager::new();
    let today = 20261215i64;

    let acc = AuthCharService::register(&db, "xianbond_e2e", "secret_pass_123").unwrap();
    let (cid, _) = AuthCharService::create_character(&db, &data, acc, "结交剑侠", ClassId::Tianjian).unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let ent = WorldManager::load_entity_summary(&db, &data, cid).unwrap();
    let _ = world.enter_map(ent, "M01", None, tx).unwrap();

    // 1. QueryRoster returns all 63 humanized NPCs aligned to player's concrete TianGan rating
    let roster = bond.build_roster_sync(&db, &data, &parties, cid, today).unwrap();
    let NpcBondServerMsg::RosterSync {
        talked_today_count,
        daily_talk_limit,
        bonds,
        player_rating_label,
        ..
    } = roster
    else {
        panic!("expected RosterSync");
    };
    assert_eq!(talked_today_count, 0);
    assert_eq!(daily_talk_limit, 10);
    assert!(bonds.len() >= 63);
    assert!(!player_rating_label.is_empty());

    // 2. Low affinity (0) party invite MUST be declined
    let (low_inv, snap_opt) = bond
        .invite_npc_to_party(&db, &data, &world, &parties, cid, "npc_m02_qingqiu_envoy", Some(0))
        .unwrap();
    assert!(snap_opt.is_none());
    let NpcBondServerMsg::InviteOutcome { accepted, probability_pct, .. } = low_inv else {
        panic!("expected InviteOutcome");
    };
    assert!(!accepted);
    assert_eq!(probability_pct, 0);

    // 3. Talk to 10 distinct NPCs -> all 10 succeed; repeat talk with #1 does NOT burn a slot; #11 is blocked!
    let npc_ids: Vec<String> = data.npcs.npcs.iter().take(11).map(|n| n.id.clone()).collect();
    let mut pk_event_id = None;
    for (idx, nid) in npc_ids[..10].iter().enumerate() {
        let seed_override = if idx == 1 {
            let npc = data.npc(nid).unwrap();
            (1..500u64).find(|&s| {
                xianbond::roll_dialogue_event(npc, &player_rating_label, s).kind
                    == xianbond::NpcEventKind::PkChallenge
            })
        } else {
            Some(100 + idx as u64)
        };
        let out = bond.talk_npc(&db, &data, cid, nid, today, seed_override).unwrap();
        let NpcBondServerMsg::TalkOutcome {
            talked_today_count,
            limit_reached,
            already_talked_today,
            event,
            ..
        } = out
        else {
            panic!("expected TalkOutcome");
        };
        assert!(!limit_reached);
        assert!(!already_talked_today);
        assert_eq!(talked_today_count, (idx + 1) as u8);
        if idx == 1 {
            let ev = event.expect("PK event rolled");
            assert_eq!(ev.event_kind, "pk_challenge");
            pk_event_id = Some(ev.event_id);
        }
    }

    // Repeat talk with npc #0 does not consume extra quota
    let rep = bond.talk_npc(&db, &data, cid, &npc_ids[0], today, None).unwrap();
    assert!(matches!(
        rep,
        NpcBondServerMsg::TalkOutcome {
            already_talked_today: true,
            limit_reached: false,
            talked_today_count: 10,
            ..
        }
    ));

    // 11th distinct NPC blocked at 10/10!
    let blocked = bond.talk_npc(&db, &data, cid, &npc_ids[10], today, None).unwrap();
    assert!(matches!(
        blocked,
        NpcBondServerMsg::TalkOutcome {
            limit_reached: true,
            talked_today_count: 10,
            daily_talk_limit: 10,
            ..
        }
    ));

    // 4. Accept PK random event -> launches REAL live battle against forge master + his fixed pet!
    let ev_id = pk_event_id.expect("pk_event_id");
    let (ev_res, pk_battle_opt) = bond
        .respond_dialogue_event(&db, &data, &world, &sessions, &pvp, cid, ev_id, 1)
        .unwrap();
    assert!(matches!(
        ev_res,
        NpcBondServerMsg::EventResolved {
            battle_started: true,
            ..
        }
    ));
    let pk_snap = pk_battle_opt.expect("live PK battle snapshot");
    let npc_forge = data.npc(&npc_ids[1]).unwrap();
    assert!(pk_snap.units.iter().any(|u| {
        u.unit_ref.side == BattleSide::TeamB
            && !u.is_pet
            && u.name == npc_forge.name
            && u.class_id == Some(npc_forge.class_id)
    }));
    assert!(pk_snap.units.iter().any(|u| {
        u.unit_ref.side == BattleSide::TeamB
            && u.is_pet
            && u.name == npc_forge.fixed_pet.pet_name
    }));

    // Retreat cleanly to verify PK battle settlement (+18 affinity & silver, zero durability loss!)
    let pre_pk_bond = db.get_npc_bond(cid, &npc_ids[1]).unwrap();
    let _ = drain_msgs(&mut rx);
    pvp.submit_turn_command(
        &db,
        &data,
        &world,
        &sessions,
        &pet_realm,
        cid,
        pk_snap.battle_id,
        pk_snap.turn,
        TurnCommand::Retreat,
        None,
    )
    .unwrap();
    let res_msgs = drain_msgs(&mut rx);
    assert!(res_msgs
        .iter()
        .any(|m| matches!(m, ServerMsg::BattleEnd { .. })));
    assert!(res_msgs.iter().any(|m| matches!(
        m,
        ServerMsg::NpcBond(NpcBondServerMsg::EventResolved {
            battle_started: false,
            ..
        })
    )));
    let post_pk_bond = db.get_npc_bond(cid, &npc_ids[1]).unwrap();
    assert!(post_pk_bond.affinity >= pre_pk_bond.affinity + xianbond::PK_LOSS_AFFINITY_GAIN);
    assert_eq!(post_pk_bond.pk_losses, 1);

    // 5. Raise affinity >= 300 -> party invite 100% accepted, NPC enters PartySnapshot & fights in real PVE with fixed pet!
    db.apply_npc_event_settlement(cid, today, "npc_m02_qingqiu_envoy", 310, 0, None)
        .unwrap();
    let (hi_inv, party_snap_opt) = bond
        .invite_npc_to_party(&db, &data, &world, &parties, cid, "npc_m02_qingqiu_envoy", Some(99))
        .unwrap();
    assert!(matches!(
        hi_inv,
        NpcBondServerMsg::InviteOutcome {
            accepted: true,
            probability_pct: 100,
            ..
        }
    ));
    let ps = party_snap_opt.expect("party snapshot with NPC teammate");
    assert_eq!(ps.members.len(), 2);
    let npc_member = ps.members.iter().find(|m| m.is_npc).expect("NPC member in party");
    let qingqiu = data.npc("npc_m02_qingqiu_envoy").unwrap();
    assert_eq!(npc_member.npc_id.as_deref(), Some("npc_m02_qingqiu_envoy"));
    assert_eq!(npc_member.class_id, qingqiu.class_id);
    assert_eq!(npc_member.pet_name.as_deref(), Some(qingqiu.fixed_pet.pet_name.as_str()));
    assert!(!npc_member.rating_label.is_empty());

    // Enter interactive PVE (dao_sparring) with recruited NPC teammate!
    let (pve_snap, _) = pvp
        .start_interactive_pve_with_star(
            &db,
            &data,
            &world,
            &sessions,
            &parties,
            cid,
            "dao_sparring",
            Some(ChallengeStar::Star2Wu),
            today,
        )
        .unwrap();
    assert!(pve_snap.units.iter().any(|u| {
        u.unit_ref.side == BattleSide::TeamA
            && !u.is_pet
            && u.name == qingqiu.name
            && u.class_id == Some(qingqiu.class_id)
    }));
    assert!(pve_snap.units.iter().any(|u| {
        u.unit_ref.side == BattleSide::TeamA
            && u.is_pet
            && u.name == qingqiu.fixed_pet.pet_name
    }));

    // Submit 1 turn (player defends, recruited NPC + fixed pet auto-act via AI without deadlock!)
    let _ = drain_msgs(&mut rx);
    pvp.submit_turn_command(
        &db,
        &data,
        &world,
        &sessions,
        &pet_realm,
        cid,
        pve_snap.battle_id,
        pve_snap.turn,
        TurnCommand::Defend,
        None,
    )
    .unwrap();
    let turn_msgs = drain_msgs(&mut rx);
    assert!(turn_msgs
        .iter()
        .any(|m| matches!(m, ServerMsg::TurnResolution { turn: 1, .. })));

    let _ = pvp.submit_turn_command(
        &db,
        &data,
        &world,
        &sessions,
        &pet_realm,
        cid,
        pve_snap.battle_id,
        2,
        TurnCommand::Retreat,
        None,
    );
    let _ = parties.remove_npc_companion(&world, cid, "npc_m02_qingqiu_envoy").unwrap();
    assert!(parties.recruited_npc_ids_for(cid).is_empty());
}
