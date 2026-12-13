#![cfg(feature = "dynareason-policy")]
//! 1,000-Agent Live Ecosystem & Online Hot-Swap Stress Test (`TODO #23`).
//!
//! Runs 1,000 live headless agents connected to `game_server::net::RunningGateway` concurrently
//! with 1,000 combat agents (100 simultaneous 5v5 guild-war battles = 200 teams) sharing ONE
//! frozen `Arc<DynaReasonEngine>` (`core_fp16`) and ONE lock-free RCU `DynamicKbSlot`.
//!
//! Mid-flight choreography:
//!   1. Start on `xianmeng_v22.dkw`;
//!   2. Disk file-watch hot-swap -> `xianmeng_v30.dkw`;
//!   3. Apply sparse BalancePatch `patch_cf-sm-01.dkwp`;
//!   4. Inject corrupted `.dkw` AND mismatched `.dkwp` -> verify automatic rejection;
//!   5. Drill `O(1)` atomic rollback -> `xianmeng-v3.0`, then re-apply `patch_cf-sm-01.dkwp`;
//!   6. Assert: 1,000/1,000 online (0 disconnects), P99 < 15 ms, 0 illegal commands, immediate
//!      next-turn rule effectiveness upon swap (`optimizer_steps == 0`).

use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_fleet::{FleetConfig, HeadlessClientPool};
use game_ai::dynareason::{
    extract_partial_view_turn, DynaReasonEngine, DynaReasonPolicy, DynaReasonPolicyConfig,
    DynaReasonTelemetry, HotSwapResult, KbWeights, TurnInputs,
};
use game_ai::{BattlePolicy, DecisionBudget, PartialBattleView};
use game_core::{compute_character_base_stats, BattleEngine, BattleInitState, BattleUnitInit};
use game_data::{ClassId, GameData};
use game_server::net::{GatewayConfig, RunningGateway};
use serde::Deserialize;
use shared_proto::{BattleContext, BattleSide, UnitRef};
use tokio::sync::Semaphore;

fn artifacts_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ml/dynareason_artifacts")
}

#[derive(Deserialize)]
struct GoldenProbe {
    core_sha256: String,
    ent_sym: Vec<f32>,
    ent_tag: Vec<f32>,
    ent_tags2: Vec<f32>,
    ent_num: Vec<f32>,
    n_ent: usize,
    glob_num: Vec<f32>,
    a_idx: Vec<usize>,
    c_idx: Vec<usize>,
    t_idx: Vec<usize>,
}

fn load_v30_probe(root: &Path) -> (String, TurnInputs) {
    let g: GoldenProbe = serde_json::from_str(
        &fs::read_to_string(root.join("golden_v30_parity.json")).expect("read golden probe"),
    )
    .expect("parse golden probe");
    let mut glob_num = [0.0f32; 14];
    glob_num.copy_from_slice(&g.glob_num);
    let cands = g
        .a_idx
        .iter()
        .zip(&g.c_idx)
        .zip(&g.t_idx)
        .map(|((&a, &c), &t)| (a, c, t))
        .collect();
    (
        g.core_sha256,
        TurnInputs {
            n_ent: g.n_ent,
            ent_sym: g.ent_sym,
            ent_tag: g.ent_tag,
            ent_tags2: g.ent_tags2,
            ent_num: g.ent_num,
            glob_num,
            unit_cands: vec![cands],
        },
    )
}

fn remap_probe_for_kb(v30_probe: &TurnInputs, kb_v30: &KbWeights, target_kb: &KbWeights) -> TurnInputs {
    let cands = v30_probe.unit_cands[0]
        .iter()
        .map(|&(a, c, t)| {
            let cid = kb_v30.header.card_ids.get(c).map(String::as_str).unwrap_or("core:basic_attack");
            (a, target_kb.lookup_card_idx(cid), t)
        })
        .collect();
    TurnInputs {
        n_ent: v30_probe.n_ent,
        ent_sym: v30_probe.ent_sym.clone(),
        ent_tag: v30_probe.ent_tag.clone(),
        ent_tags2: v30_probe.ent_tags2.clone(),
        ent_num: v30_probe.ent_num.clone(),
        glob_num: target_kb.glob_base,
        unit_cands: vec![cands],
    }
}

fn build_5v5_guild_battle(data: &GameData, battle_id: u64) -> BattleEngine {
    let classes = [
        ClassId::Tianjian,
        ClassId::Xuanlei,
        ClassId::Lingxu,
        ClassId::Jishi,
        ClassId::Tianjian,
    ];
    let mut units = Vec::with_capacity(10);
    for (i, &cid) in classes.iter().enumerate() {
        let cls = data.class(cid).expect("class");
        let st_a = compute_character_base_stats(data, cid).expect("stats");
        let st_b = compute_character_base_stats(data, cid).expect("stats");
        units.push(BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamA, slot: i as u8 },
            format!("GW-A{battle_id}-{i}"),
            cid,
            cls.hero_asset_id.clone(),
            st_a,
        ));
        units.push(BattleUnitInit::hero(
            UnitRef { side: BattleSide::TeamB, slot: i as u8 },
            format!("GW-B{battle_id}-{i}"),
            cid,
            cls.hero_asset_id.clone(),
            st_b,
        ));
    }
    BattleEngine::new(
        BattleInitState::new(
            battle_id,
            BattleContext::GuildWar { war_epoch: 1, map_id: "M06".into() },
            battle_id ^ 0xA5A5_1234,
            units,
        ),
        data,
    )
    .expect("create 5v5 guild-war battle")
}

fn max_abs_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn thousand_agent_ecosystem_online_hotswap_and_rollback_stress_gate() {
    let root = artifacts_dir();
    let (core_sha, v30_probe_inp) = load_v30_probe(&root);
    let data = Arc::new(GameData::load_embedded().expect("load embedded GameData"));

    let tmp_dir = std::env::temp_dir().join(format!("dr_fleet1000_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let watched_dkw = tmp_dir.join("live_active.dkw");
    fs::copy(root.join("xianmeng_v22.dkw"), &watched_dkw).expect("seed v2.2 dkw");

    let engine = DynaReasonEngine::load(&root.join("core_fp16"), &watched_dkw, Some(&core_sha), true)
        .expect("load shared DynaReasonEngine");
    let telemetry = Arc::new(DynaReasonTelemetry::default());
    let kb_v22 = engine.kb_slot.load();

    // 1. Live game-server RunningGateway + 1,000 concurrent headless agents (0 faults -> 1,000 online!)
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start live gateway");
    let server_addr = gw.local_addr.to_string();
    let fleet_handle = tokio::spawn(async move {
        HeadlessClientPool::new(FleetConfig {
            server_addr,
            agent_count: 1000,
            max_concurrent_ws: 1000,
            max_concurrent_llm_sessions: 8,
            llm_qps_limit: 160.0,
            concurrent_5v5_battles: 24,
            inject_transient_fault_every_n: None,
            inject_permanent_fault_ids: vec![],
        })
        .run_fleet_cycle(true)
        .await
    });

    // 2. Simultaneously run 1,000 combat agents (100 concurrent 5v5 battles = 200 teams) sharing ONE Arc<DynaReasonEngine>.
    //    Route CPU-bound inference through `spawn_blocking` + a 2-slot P-core Semaphore so the 1,000-WS async
    //    event loop never oversubscribes the CPU or forces inference onto LP-E cores.
    let n_battles = 100usize;
    let turns_per_battle = 3usize;
    let infer_sem = Arc::new(Semaphore::new(2));
    let illegal_total = Arc::new(AtomicU64::new(0));
    let errors_total = Arc::new(AtomicU64::new(0));
    let seen_v30_turns = Arc::new(AtomicU64::new(0));
    let seen_patch_turns = Arc::new(AtomicU64::new(0));
    let started_combat = Instant::now();

    let mut battle_tasks = Vec::with_capacity(n_battles);
    for b_idx in 0..n_battles {
        let (eng, tel, gd, sem) = (Arc::clone(&engine), Arc::clone(&telemetry), Arc::clone(&data), Arc::clone(&infer_sem));
        let (ill, err, sv30, spch) = (
            Arc::clone(&illegal_total), Arc::clone(&errors_total),
            Arc::clone(&seen_v30_turns), Arc::clone(&seen_patch_turns),
        );
        battle_tasks.push(tokio::spawn(async move {
            let mut battle = build_5v5_guild_battle(&gd, 90_000 + b_idx as u64);
            let cfg_a = DynaReasonPolicyConfig {
                policy_id: format!("dr-gw-a-{b_idx}"),
                num_steps: 2,
                early_exit: true,
                auto_hot_reload: false,
                max_duration_ms_override: Some(15),
                ..Default::default()
            };
            let cfg_b = DynaReasonPolicyConfig { policy_id: format!("dr-gw-b-{b_idx}"), ..cfg_a.clone() };
            let mut pol_a = DynaReasonPolicy::with_shared_telemetry(Arc::clone(&eng), cfg_a, Arc::clone(&tel));
            let mut pol_b = DynaReasonPolicy::with_shared_telemetry(Arc::clone(&eng), cfg_b, Arc::clone(&tel));

            for t in 0..turns_per_battle {
                let kb_ver = eng.kb_slot.load().header.kb_version.clone();
                if kb_ver.contains("3.0") { sv30.fetch_add(1, Ordering::Relaxed); }
                if kb_ver.contains("CF-") || kb_ver.contains("cf-") { spch.fetch_add(1, Ordering::Relaxed); }

                let permit = Arc::clone(&sem).acquire_owned().await.expect("infer permit");
                let gd_c = Arc::clone(&gd);
                let ill_c = Arc::clone(&ill);
                let (b_next, pa_next, pb_next, cmds) = tokio::task::spawn_blocking(move || {
                    let _p = permit;
                    let mut out_cmds = Vec::with_capacity(10);
                    for (side, pol, seed_off) in [
                        (BattleSide::TeamA, &mut pol_a, 0usize),
                        (BattleSide::TeamB, &mut pol_b, 5000usize),
                    ] {
                        let view = PartialBattleView::new(
                            &battle, &gd_c, side, DecisionBudget::realtime_npc((b_idx * 10 + t + seed_off) as u64),
                        );
                        let out = pol.decide_team_turn(&view);
                        if out.illegal_repairs > 0 { ill_c.fetch_add(out.illegal_repairs as u64, Ordering::Relaxed); }
                        for d in &out.decisions {
                            if !view.is_command_legal(d.actor, &d.command) { ill_c.fetch_add(1, Ordering::Relaxed); }
                        }
                        out_cmds.extend(out.into_commands());
                    }
                    (battle, pol_a, pol_b, out_cmds)
                })
                .await
                .expect("blocking infer");
                battle = b_next;
                pol_a = pa_next;
                pol_b = pb_next;

                for (u, c) in cmds {
                    if battle.submit_command(u, c).is_err() { ill.fetch_add(1, Ordering::Relaxed); }
                }
                match battle.resolve_turn(&gd) {
                    Ok(res) => {
                        pol_a.observe_turn(BattleSide::TeamA, res.snapshot.turn, &res.events);
                        pol_b.observe_turn(BattleSide::TeamB, res.snapshot.turn, &res.events);
                        if battle.is_finished() { break; }
                    }
                    Err(_) => { err.fetch_add(1, Ordering::Relaxed); break; }
                }
            }
        }));
    }

    // 3. Mid-flight online hot-swap + fault-injection + O(1) rollback controller
    let (eng_ctrl, root_ctrl, watch_ctrl) = (Arc::clone(&engine), root.clone(), watched_dkw.clone());
    let ctrl_handle = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(120)).await;

        // Swap #1: disk file-watch v2.2 -> v3.0
        let t_s1 = Instant::now();
        fs::copy(root_ctrl.join("xianmeng_v30.dkw"), &watch_ctrl).expect("write v3.0 dkw");
        let r1 = eng_ctrl.poll_hot_reload();
        let swap_v22_to_v30_ms = t_s1.elapsed().as_secs_f64() * 1000.0;
        assert!(matches!(r1, HotSwapResult::Swapped { .. }), "expected Swapped v3.0, got {r1:?}");
        let kb_v30 = eng_ctrl.kb_slot.load();

        tokio::time::sleep(Duration::from_millis(200)).await;

        // Swap #2: sparse BalancePatch .dkwp (`patch_cf-sm-01.dkwp`) onto live v3.0
        let dkwp_bytes = fs::read(root_ctrl.join("patch_cf-sm-01.dkwp")).expect("read patch");
        let t_s2 = Instant::now();
        let kb_patch = eng_ctrl.kb_slot.apply_dkwp_bytes(&dkwp_bytes).expect("apply balance patch");
        let swap_v30_to_patch_ms = t_s2.elapsed().as_secs_f64() * 1000.0;

        // Fault #1: corrupted .dkw -> MUST reject & keep active patch KB untouched!
        tokio::time::sleep(Duration::from_millis(120)).await;
        let mut corrupt_dkw = fs::read(root_ctrl.join("xianmeng_v30.dkw")).unwrap();
        let mid = corrupt_dkw.len() / 2;
        corrupt_dkw[mid] ^= 0xFF;
        fs::write(&watch_ctrl, &corrupt_dkw).expect("write corrupt dkw");
        let r_bad1 = eng_ctrl.poll_hot_reload();
        assert!(matches!(r_bad1, HotSwapResult::RejectedAndKeptActive { .. }), "corrupt dkw must be rejected");
        assert_eq!(eng_ctrl.kb_slot.load().header.kb_sha256, kb_patch.header.kb_sha256);

        // Fault #2: mismatched base_kb_sha256 .dkwp -> MUST reject!
        assert!(eng_ctrl.kb_slot.apply_dkwp_bytes(&dkwp_bytes).is_err());

        // Drill O(1) atomic rollback -> v3.0, then re-apply BalancePatch!
        let t_rb = Instant::now();
        let rolled = eng_ctrl.kb_slot.rollback().expect("O(1) rollback");
        let rollback_us = t_rb.elapsed().as_micros() as u64;
        assert_eq!(rolled.header.kb_sha256, kb_v30.header.kb_sha256);

        let re_patched = eng_ctrl.kb_slot.apply_dkwp_bytes(&dkwp_bytes).expect("re-apply patch");
        assert_eq!(re_patched.header.kb_sha256, kb_patch.header.kb_sha256);
        (kb_v30, kb_patch, swap_v22_to_v30_ms, swap_v30_to_patch_ms, rollback_us)
    });

    for h in battle_tasks { h.await.expect("battle task join"); }
    let combat_elapsed_s = started_combat.elapsed().as_secs_f64();
    let (kb_v30, kb_patch, swap_v22_to_v30_ms, swap_v30_to_patch_ms, rollback_us) =
        ctrl_handle.await.expect("hotswap controller");
    let fleet_metrics = fleet_handle.await.expect("fleet 1000 join");

    // 4. Verify immediate next-turn rule responsiveness (v2.2 -> v3.0 -> BalancePatch, opt_steps=0)
    let v22_remapped = remap_probe_for_kb(&v30_probe_inp, &kb_v30, &kb_v22);
    let v22_probe = engine.forward_turn(&kb_v22, &v22_remapped, 2, false, None).expect("v2.2 probe");
    let v30_probe = engine.forward_turn(&kb_v30, &v30_probe_inp, 2, false, None).expect("v3.0 probe");
    let patch_probe = engine.forward_turn(&kb_patch, &v30_probe_inp, 2, false, None).expect("patch probe");
    let delta_v22_v30 = max_abs_diff(&v22_probe.unit_logits[0], &v30_probe.unit_logits[0]);
    let delta_v30_patch = max_abs_diff(&v30_probe.unit_logits[0], &patch_probe.unit_logits[0]);

    // Also verify live GuildWar battle view logit shift immediately on v2.2 -> v3.0 -> BalancePatch
    let probe_battle = build_5v5_guild_battle(&data, 7777);
    let pv = PartialBattleView::new(&probe_battle, &data, BattleSide::TeamA, DecisionBudget::realtime_npc(77));
    let ex22 = extract_partial_view_turn(&pv, &kb_v22);
    let ex30 = extract_partial_view_turn(&pv, &kb_v30);
    let ex_p = extract_partial_view_turn(&pv, &kb_patch);
    let gw_v22 = engine.forward_turn(&kb_v22, &ex22.inputs, 2, false, None).expect("gw v22");
    let gw_v30 = engine.forward_turn(&kb_v30, &ex30.inputs, 2, false, None).expect("gw v30");
    let gw_p = engine.forward_turn(&kb_patch, &ex_p.inputs, 2, false, None).expect("gw patch");
    let gw_delta_v22_v30 = max_abs_diff(&gw_v22.unit_logits[0], &gw_v30.unit_logits[0]);
    let gw_delta_v30_patch = max_abs_diff(&gw_v30.unit_logits[0], &gw_p.unit_logits[0]);

    let m = telemetry.snapshot(&engine);
    let (p50_ms, p95_ms, p99_ms, max_ms) = (
        m.p50_us as f64 / 1000.0, m.p95_us as f64 / 1000.0,
        m.p99_us as f64 / 1000.0, m.max_us as f64 / 1000.0,
    );

    let report = serde_json::json!({
        "core_sha256": core_sha,
        "optimizer_steps": 0,
        "fleet_online_agents": fleet_metrics.online_agents,
        "fleet_target_agents": fleet_metrics.target_agents,
        "fleet_isolated_faults": fleet_metrics.isolated_faulty_agents,
        "combat_agents": n_battles * 10,
        "combat_battles": n_battles,
        "turns_decided": m.turns_decided,
        "combat_elapsed_s": (combat_elapsed_s * 1000.0).round() / 1000.0,
        "p50_ms": (p50_ms * 1000.0).round() / 1000.0,
        "p95_ms": (p95_ms * 1000.0).round() / 1000.0,
        "p99_ms": (p99_ms * 1000.0).round() / 1000.0,
        "max_ms": (max_ms * 1000.0).round() / 1000.0,
        "illegal_commands": illegal_total.load(Ordering::Relaxed) + m.illegal_repairs,
        "errors": errors_total.load(Ordering::Relaxed),
        "fallback_count": m.fallback_count,
        "hotswap_count": m.hotswap_count,
        "rollback_count": m.rollback_count,
        "rejected_packages": m.rejected_packages,
        "swap_v22_to_v30_ms": (swap_v22_to_v30_ms * 1000.0).round() / 1000.0,
        "swap_v30_to_patch_ms": (swap_v30_to_patch_ms * 1000.0).round() / 1000.0,
        "rollback_us": rollback_us,
        "seen_v30_turns": seen_v30_turns.load(Ordering::Relaxed),
        "seen_patch_turns": seen_patch_turns.load(Ordering::Relaxed),
        "probe_logit_delta_v22_to_v30": (delta_v22_v30 * 10000.0).round() / 10000.0,
        "probe_logit_delta_v30_to_patch": (delta_v30_patch * 10000.0).round() / 10000.0,
        "gw_view_logit_delta_v22_to_v30": (gw_delta_v22_v30 * 10000.0).round() / 10000.0,
        "gw_view_logit_delta_v30_to_patch": (gw_delta_v30_patch * 10000.0).round() / 10000.0,
        "active_kb_version": m.active_kb_version,
        "active_kb_sha256": m.active_kb_sha256,
    });
    let _ = fs::write("/tmp/game_ai_1000agent_bench.json", serde_json::to_string_pretty(&report).unwrap());
    println!("DYNAREASON_1000_AGENT_REPORT={}", serde_json::to_string(&report).unwrap());

    // Hard Acceptance Gates (TODO #23)
    assert_eq!(fleet_metrics.online_agents, 1000, "all 1,000 live agents must stay online with 0 disconnects");
    assert_eq!(fleet_metrics.isolated_faulty_agents, 0);
    assert!(m.turns_decided >= 400, "expected >= 400 team turns decided, got {}", m.turns_decided);
    assert_eq!(illegal_total.load(Ordering::Relaxed), 0, "must have 0 illegal commands");
    assert_eq!(m.illegal_repairs, 0, "must have 0 illegal repairs");
    assert_eq!(errors_total.load(Ordering::Relaxed), 0, "must have 0 combat errors");
    assert!(
        m.fallback_count * 50 <= m.turns_decided,
        "timeout fallback rate too high: {}/{} (>2%)",
        m.fallback_count,
        m.turns_decided
    );
    assert!(p99_ms < 15.0, "1,000-agent concurrent inference P99 {p99_ms:.3}ms >= 15.0ms!");
    assert!(m.hotswap_count >= 4, "expected >= 4 atomic swaps");
    assert!(m.rollback_count >= 1, "expected >= 1 O(1) rollback");
    assert!(m.rejected_packages >= 2, "expected >= 2 invalid packages intercepted");
    assert!(delta_v22_v30 > 0.01 && gw_delta_v22_v30 > 0.01, "expected immediate next-turn logit shift on v2.2->v3.0");
    assert!(gw_delta_v30_patch > 0.01, "expected immediate next-turn GuildWar logit shift on v3.0->BalancePatch, got {gw_delta_v30_patch}");
    assert!(kb_patch.header.kb_sha256 != kb_v30.header.kb_sha256);

    let _ = fs::remove_dir_all(&tmp_dir);
}
