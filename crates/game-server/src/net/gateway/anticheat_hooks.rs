//! Server-side business anti-cheat runtime hooks bridging `xian-shield-server` pure rules
//! into `game-server` movement, combat, market, and dispatch paths (zero internal leakage).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use game_data::{ChallengeStar, DialogueChallengeKind};
use shared_proto::{ClientMsg, GameErrorCode};
use crate::db::{params, Database};
use tokio::sync::mpsc;
use xian_shield_server::{
    default_domain_spec, evaluate_action_cadence, evaluate_challenge_star_clear_anomaly,
    evaluate_challenge_start_cadence, evaluate_commission_accept_cadence,
    evaluate_domain_rate, evaluate_life_craft_cadence, evaluate_life_vigor_win_trade,
    evaluate_market_trade, evaluate_movement_step, evaluate_pet_realm_spawn_engage,
    evaluate_pet_realm_step, evaluate_risk_policy, evaluate_state_transition,
    evaluate_sync_snipe_cluster, ChallengeStarLaunchTrackState, ChallengeStarRuleConfig, ActionDomain, AuditEventRecord, CadenceRuleConfig, CadenceState,
    ContentionActionSample, DesensitizedExternalCode, DomainBucketState, EconomyRuleConfig,
    LifeActionCadenceState, LifeRuleConfig, LifeVigorWinTradeSample, MarketTradeSample,
    MovementRuleConfig, MovementTrackState, MovementVerdict, PetRealmRuleConfig,
    PetRealmSpawnSnipeState, PetRealmStepTrackState, PolicyDecision, RiskAction,
    record_challenge_dialogue_open, RiskPolicyConfig, RuleFinding, SessionRiskState,
};
use xian_shield_wire::{ShieldClientKind, ShieldPolicyMode};

use super::anticheat_classify::{
    classify_challenge_tier_action, classify_contention_target, classify_life_commission_accept,
    classify_life_craft_action, classify_msg_domain, classify_state_action,
    ChallengeTierAnticheatTag,
};

const MAX_CONTENTION_SAMPLES: usize = 512;
const MAX_AUDIT_RING: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreDispatchVerdict {
    Allow,
    Reject(GameErrorCode),
    Kick(GameErrorCode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveHookVerdict {
    Allow,
    RejectAndCorrect {
        safe_x: u16,
        safe_y: u16,
        code: GameErrorCode,
        kick: bool,
    },
}

/// Stateful per-gateway container driving pure `xian-shield-server` rules across all sessions.
pub struct BusinessAnticheatGuard {
    move_cfg: MovementRuleConfig,
    cadence_cfg: CadenceRuleConfig,
    econ_cfg: EconomyRuleConfig,
    life_cfg: LifeRuleConfig,
    pet_realm_cfg: PetRealmRuleConfig,
    challenge_star_cfg: ChallengeStarRuleConfig,
    risk_cfg: RiskPolicyConfig,
    movement: Mutex<HashMap<u64, MovementTrackState>>,
    buckets: Mutex<HashMap<(u64, ActionDomain), DomainBucketState>>,
    cadence: Mutex<HashMap<(u64, ActionDomain), CadenceState>>,
    life_commission_cadence: Mutex<HashMap<u64, LifeActionCadenceState>>,
    life_craft_cadence: Mutex<HashMap<u64, LifeActionCadenceState>>,
    pet_realm_steps: Mutex<HashMap<u64, PetRealmStepTrackState>>,
    pet_realm_snipes: Mutex<HashMap<u64, PetRealmSpawnSnipeState>>,
    pet_realm_spawn_broadcast_ms: Mutex<HashMap<u64, u64>>,
    challenge_star_launches: Mutex<HashMap<u64, ChallengeStarLaunchTrackState>>,
    risk: Mutex<HashMap<u64, SessionRiskState>>,
    source_by_account: Mutex<HashMap<u64, [u8; 16]>>,
    recent_contention: Mutex<VecDeque<ContentionActionSample>>,
    audit_ring: Mutex<VecDeque<AuditEventRecord>>,
    audit_sink: Mutex<Option<mpsc::Sender<AuditEventRecord>>>,
    persisted_audit_counter: Arc<AtomicU64>,
}

impl Default for BusinessAnticheatGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl BusinessAnticheatGuard {
    pub fn new() -> Self {
        Self {
            move_cfg: MovementRuleConfig::default(),
            cadence_cfg: CadenceRuleConfig::default(),
            econ_cfg: EconomyRuleConfig::default(),
            life_cfg: LifeRuleConfig::default(),
            pet_realm_cfg: PetRealmRuleConfig::default(),
            challenge_star_cfg: ChallengeStarRuleConfig::default(),
            risk_cfg: RiskPolicyConfig::default(),
            movement: Mutex::new(HashMap::new()),
            buckets: Mutex::new(HashMap::new()),
            cadence: Mutex::new(HashMap::new()),
            life_commission_cadence: Mutex::new(HashMap::new()),
            life_craft_cadence: Mutex::new(HashMap::new()),
            pet_realm_steps: Mutex::new(HashMap::new()),
            pet_realm_snipes: Mutex::new(HashMap::new()),
            pet_realm_spawn_broadcast_ms: Mutex::new(HashMap::new()),
            challenge_star_launches: Mutex::new(HashMap::new()),
            risk: Mutex::new(HashMap::new()),
            source_by_account: Mutex::new(HashMap::new()),
            recent_contention: Mutex::new(VecDeque::with_capacity(MAX_CONTENTION_SAMPLES)),
            audit_ring: Mutex::new(VecDeque::with_capacity(MAX_AUDIT_RING)),
            audit_sink: Mutex::new(None),
            persisted_audit_counter: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn attach_audit_sink(&self, tx: mpsc::Sender<AuditEventRecord>) {
        *self.audit_sink.lock().unwrap() = Some(tx);
    }

    pub fn persisted_counter_handle(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.persisted_audit_counter)
    }

    pub fn persisted_audit_count(&self) -> u64 {
        self.persisted_audit_counter.load(Ordering::Relaxed)
    }

    pub fn bind_account_source(&self, account_id: u64, source_ip_hash: [u8; 16]) {
        self.source_by_account
            .lock()
            .unwrap()
            .insert(account_id, source_ip_hash);
    }

    pub fn anchor_movement(&self, char_id: u64, map_id: &str, x: u16, y: u16, now_ms: u64) {
        let state = MovementTrackState::anchored(map_id, x, y, now_ms, &self.move_cfg);
        self.movement.lock().unwrap().insert(char_id, state);
    }

    /// Evaluate movement physics (anti-teleport, anti-speed, wall-clip) before mutating `WorldManager`.
    #[allow(clippy::too_many_arguments)]
    pub fn check_movement(
        &self,
        account_id: u64,
        char_id: u64,
        map_id: &str,
        cur_x: u16,
        cur_y: u16,
        target_x: u16,
        target_y: u16,
        target_walkable: bool,
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> MoveHookVerdict {
        if matches!(mode, ShieldPolicyMode::Off) {
            return MoveHookVerdict::Allow;
        }
        let prev = {
            let mut map = self.movement.lock().unwrap();
            map.entry(char_id)
                .or_insert_with(|| {
                    MovementTrackState::anchored(map_id, cur_x, cur_y, now_ms, &self.move_cfg)
                })
                .clone()
        };

        let (next_mv, verdict) = evaluate_movement_step(
            &prev,
            map_id,
            target_x,
            target_y,
            now_ms,
            target_walkable,
            &self.move_cfg,
        );
        self.movement.lock().unwrap().insert(char_id, next_mv);

        match verdict {
            MovementVerdict::Allow => MoveHookVerdict::Allow,
            MovementVerdict::RejectAndCorrect {
                safe_x,
                safe_y,
                finding,
            } => {
                let dec = self.apply_findings(
                    account_id,
                    Some(char_id),
                    &[finding],
                    now_ms,
                    mode,
                    client_kind,
                );
                if dec.enforced {
                    let kick = matches!(
                        dec.effective_action,
                        RiskAction::KickSession | RiskAction::SuspendAccount
                    );
                    let code = if kick {
                        GameErrorCode::SessionInvalidated
                    } else {
                        GameErrorCode::BadRequest
                    };
                    MoveHookVerdict::RejectAndCorrect {
                        safe_x,
                        safe_y,
                        code,
                        kick,
                    }
                } else {
                    MoveHookVerdict::Allow
                }
            }
        }
    }

    /// Pre-dispatch rate, robotic cadence, state-transition, and multi-account sync-snipe checks.
    #[allow(clippy::too_many_arguments)]
    pub fn check_pre_dispatch(
        &self,
        account_id: u64,
        char_id: Option<u64>,
        source_ip_hash: [u8; 16],
        msg: &ClientMsg,
        in_battle: bool,
        map_is_pvp: bool,
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> PreDispatchVerdict {
        if matches!(mode, ShieldPolicyMode::Off) {
            return PreDispatchVerdict::Allow;
        }
        self.bind_account_source(account_id, source_ip_hash);

        let domain = classify_msg_domain(msg);
        let mut findings = Vec::new();

        // 1. Per-domain token bucket
        let spec = default_domain_spec(domain);
        let rate_finding = {
            let mut bmap = self.buckets.lock().unwrap();
            let cur = *bmap
                .entry((account_id, domain))
                .or_insert_with(|| DomainBucketState::full(spec, now_ms));
            let (next, finding) = evaluate_domain_rate(cur, domain, now_ms, spec);
            bmap.insert((account_id, domain), next);
            finding
        };
        if let Some(f) = rate_finding {
            findings.push(f);
        }

        // 2. Robotic cadence detection on high-sensitivity domains
        if matches!(
            domain,
            ActionDomain::Market | ActionDomain::CraftForge | ActionDomain::Combat
        ) {
            let cad_finding = {
                let mut cmap = self.cadence.lock().unwrap();
                let cur = cmap.entry((account_id, domain)).or_default().clone();
                let (next, finding) = evaluate_action_cadence(cur, domain, now_ms, &self.cadence_cfg);
                cmap.insert((account_id, domain), next);
                finding
            };
            if let Some(f) = cad_finding {
                findings.push(f);
            }
        }

        // 2b. XianLife commission script-snipe & crafting macro cadence protection
        if let Some(commission_id) = classify_life_commission_accept(msg) {
            let finding = {
                let mut cmap = self.life_commission_cadence.lock().unwrap();
                let prev = cmap.get(&account_id).cloned().unwrap_or_default();
                let (next, finding) =
                    evaluate_commission_accept_cadence(&prev, now_ms, commission_id, &self.life_cfg);
                cmap.insert(account_id, next);
                finding
            };
            if let Some(f) = finding {
                findings.push(f);
            }
        }
        if let Some(action_label) = classify_life_craft_action(msg) {
            let finding = {
                let mut cmap = self.life_craft_cadence.lock().unwrap();
                let prev = cmap.get(&account_id).cloned().unwrap_or_default();
                let (next, finding) =
                    evaluate_life_craft_cadence(&prev, now_ms, action_label, &self.life_cfg);
                cmap.insert(account_id, next);
                finding
            };
            if let Some(f) = finding {
                findings.push(f);
            }
        }

        // 2c. XianTier dialogue-offer tracking & millisecond blind-launch burst detection
        if let Some(tag) = classify_challenge_tier_action(msg) {
            let mut lmap = self.challenge_star_launches.lock().unwrap();
            let prev = lmap.get(&account_id).cloned().unwrap_or_default();
            match tag {
                ChallengeTierAnticheatTag::OpenChallengeDialogue { .. } => {
                    lmap.insert(account_id, record_challenge_dialogue_open(&prev, now_ms));
                }
                ChallengeTierAnticheatTag::StartChallenge { kind, star, .. } => {
                    let star_u8 = star.map_or(0, ChallengeStar::as_u8);
                    let (next, burst_findings) = evaluate_challenge_start_cadence(
                        &prev,
                        kind.code(),
                        star_u8,
                        now_ms,
                        &self.challenge_star_cfg,
                    );
                    lmap.insert(account_id, next);
                    findings.extend(burst_findings);
                }
                ChallengeTierAnticheatTag::QueryStarRecords => {}
            }
        }

        // 3. Authoritative state-machine transition check
        if let Some(ps_act) = classify_state_action(msg) {
            if let Some(f) = evaluate_state_transition(in_battle, map_is_pvp, ps_act) {
                findings.push(f);
            }
        }

        // 4. Multi-account same-source zero-latency contention snipe detection
        if let Some(target_key) = classify_contention_target(msg) {
            let sample = ContentionActionSample {
                account_id,
                source_hash: source_ip_hash,
                target_key,
                ts_ms: now_ms,
            };
            let snipe_finding = {
                let mut ring = self.recent_contention.lock().unwrap();
                let slice: Vec<_> = ring.iter().cloned().collect();
                let finding = evaluate_sync_snipe_cluster(&slice, &sample, &self.econ_cfg);
                if ring.len() >= MAX_CONTENTION_SAMPLES {
                    ring.pop_front();
                }
                ring.push_back(sample);
                finding
            };
            if let Some(f) = snipe_finding {
                findings.push(f);
            }
        }

        if findings.is_empty() {
            return PreDispatchVerdict::Allow;
        }
        let dec = self.apply_findings(account_id, char_id, &findings, now_ms, mode, client_kind);
        match dec.external_code {
            DesensitizedExternalCode::Ok => PreDispatchVerdict::Allow,
            DesensitizedExternalCode::RateLimited => {
                PreDispatchVerdict::Reject(GameErrorCode::RateLimited)
            }
            DesensitizedExternalCode::BadRequest => {
                PreDispatchVerdict::Reject(GameErrorCode::BadRequest)
            }
            DesensitizedExternalCode::SessionInvalidated => {
                PreDispatchVerdict::Kick(GameErrorCode::SessionInvalidated)
            }
        }
    }

    /// Evaluate a settled market trade for silver-laundering & same-source collusion.
    #[allow(clippy::too_many_arguments)]
    pub fn record_market_trade(
        &self,
        buyer_account_id: u64,
        buyer_char_id: u64,
        seller_account_id: u64,
        price_silver: u64,
        reference_median_silver: u64,
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> PolicyDecision {
        let (buyer_src, seller_src) = {
            let map = self.source_by_account.lock().unwrap();
            (
                map.get(&buyer_account_id).copied().unwrap_or([0xA1u8; 16]),
                map.get(&seller_account_id).copied().unwrap_or([0xB2u8; 16]),
            )
        };
        let sample = MarketTradeSample {
            buyer_account_id,
            seller_account_id,
            buyer_source_hash: buyer_src,
            seller_source_hash: seller_src,
            price_silver,
            reference_median_silver,
        };
        let findings = evaluate_market_trade(&sample, &self.econ_cfg);
        self.apply_findings(
            buyer_account_id,
            Some(buyer_char_id),
            &findings,
            now_ms,
            mode,
            client_kind,
        )
    }

    /// Report suspicious PVP vigor win-trading / 1-turn quick-retreat boosting to risk scorer & audit sink.
    #[allow(clippy::too_many_arguments)]
    pub fn record_life_vigor_win_trade_suspect(
        &self,
        account_id: u64,
        char_id: u64,
        battle_id: u64,
        opponent_char_id: Option<u64>,
        same_opp_wins_24h: u32,
        quick_retreat: bool,
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> PolicyDecision {
        self.record_life_vigor_win_trade_pair(
            account_id,
            char_id,
            opponent_char_id,
            opponent_char_id,
            battle_id,
            same_opp_wins_24h,
            quick_retreat,
            now_ms,
            mode,
            client_kind,
        )
    }

    /// Pair-aware PVP vigor win-trade & same-source collusion evaluator routed through `xian-shield-server`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_life_vigor_win_trade_pair(
        &self,
        winner_account_id: u64,
        winner_char_id: u64,
        opponent_account_id: Option<u64>,
        opponent_char_id: Option<u64>,
        battle_id: u64,
        same_opp_wins_24h: u32,
        quick_retreat: bool,
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> PolicyDecision {
        let (winner_src, opp_src) = {
            let map = self.source_by_account.lock().unwrap();
            (
                map.get(&winner_account_id).copied(),
                opponent_account_id.and_then(|aid| map.get(&aid).copied()),
            )
        };
        let sample = LifeVigorWinTradeSample {
            winner_account_id,
            winner_char_id,
            opponent_account_id,
            opponent_char_id,
            winner_source_hash: winner_src,
            opponent_source_hash: opp_src,
            battle_id,
            same_opp_wins_24h,
            quick_retreat,
        };
        let findings = evaluate_life_vigor_win_trade(&sample, &self.life_cfg);
        self.apply_findings(
            winner_account_id,
            Some(winner_char_id),
            &findings,
            now_ms,
            mode,
            client_kind,
        )
    }

    /// Record the exact server broadcast timestamp of an hourly `L01` visible Bing+ spawn.
    pub fn record_pet_realm_spawn_broadcast(&self, spawn_id: u64, broadcast_ts_ms: u64) {
        let mut map = self.pet_realm_spawn_broadcast_ms.lock().unwrap();
        if map.len() > 256 {
            map.clear();
        }
        map.insert(spawn_id, broadcast_ts_ms);
    }

    /// Evaluate a validated `L01` step for A<->B oscillation bots, constant-ms macros & nonstop marathons.
    #[allow(clippy::too_many_arguments)]
    pub fn check_pet_realm_step(
        &self,
        account_id: u64,
        char_id: u64,
        x: u16,
        y: u16,
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> PreDispatchVerdict {
        if matches!(mode, ShieldPolicyMode::Off) {
            return PreDispatchVerdict::Allow;
        }
        let findings = {
            let mut smap = self.pet_realm_steps.lock().unwrap();
            let prev = smap.get(&account_id).cloned().unwrap_or_default();
            let (next, findings) =
                evaluate_pet_realm_step(&prev, x, y, now_ms, &self.pet_realm_cfg);
            smap.insert(account_id, next);
            findings
        };
        if findings.is_empty() {
            return PreDispatchVerdict::Allow;
        }
        let dec = self.apply_findings(account_id, Some(char_id), &findings, now_ms, mode, client_kind);
        verdict_from_policy_decision(&dec)
    }

    /// Evaluate `EngagePetRealmSpawn` for forged non-`L01` map calls & sub-80ms macro spawn-sniping.
    #[allow(clippy::too_many_arguments)]
    pub fn check_pet_realm_spawn_engage(
        &self,
        account_id: u64,
        char_id: u64,
        spawn_id: u64,
        player_map_id: &str,
        expected_pet_realm_map_id: &str,
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> PreDispatchVerdict {
        if matches!(mode, ShieldPolicyMode::Off) {
            return PreDispatchVerdict::Allow;
        }
        let bcast_ms = self
            .pet_realm_spawn_broadcast_ms
            .lock()
            .unwrap()
            .get(&spawn_id)
            .copied();
        let findings = {
            let mut smap = self.pet_realm_snipes.lock().unwrap();
            let prev = smap.get(&account_id).cloned().unwrap_or_default();
            let (next, findings) = evaluate_pet_realm_spawn_engage(
                &prev,
                spawn_id,
                player_map_id,
                expected_pet_realm_map_id,
                bcast_ms,
                now_ms,
                &self.pet_realm_cfg,
            );
            smap.insert(account_id, next);
            findings
        };
        if findings.is_empty() {
            return PreDispatchVerdict::Allow;
        }
        let dec = self.apply_findings(account_id, Some(char_id), &findings, now_ms, mode, client_kind);
        verdict_from_policy_decision(&dec)
    }

    /// Evaluate post-battle XianTier clear for under-geared (`tier_gap >= 3`) abnormal speed-clears
    /// on `6★ 甲` / `7★ 甲+`. Accumulates risk score & persists `action_type = 'challenge_star_anomaly'` in `audit_logs`.
    #[allow(clippy::too_many_arguments)]
    pub fn check_challenge_star_clear_anomaly(
        &self,
        db: Option<&Database>,
        account_id: u64,
        char_id: u64,
        kind: DialogueChallengeKind,
        selected_star: ChallengeStar,
        recommended_star: ChallengeStar,
        turns_played: u16,
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> Option<PolicyDecision> {
        if matches!(mode, ShieldPolicyMode::Off) {
            return None;
        }
        let finding = evaluate_challenge_star_clear_anomaly(
            kind.code(),
            selected_star.as_u8(),
            recommended_star.as_u8(),
            turns_played,
            &self.challenge_star_cfg,
        )?;
        let dec = self.apply_findings(
            account_id,
            Some(char_id),
            std::slice::from_ref(&finding),
            now_ms,
            mode,
            client_kind,
        );
        if let Some(database) = db {
            let tier_gap = selected_star.as_u8().saturating_sub(recommended_star.as_u8());
            let detail = format!(
                r#"{{"rule":"ChallengeStarUndergearedSpeedClear","challenge_kind":"{}","selected_star":{},"recommended_star":{},"tier_gap":{},"turns_played":{},"risk_score_after":{}}}"#,
                kind.code(),
                selected_star.as_u8(),
                recommended_star.as_u8(),
                tier_gap,
                turns_played,
                self.account_risk_points(account_id)
            );
            let _ = persist_challenge_star_anomaly_audit(
                database,
                char_id,
                i64::from(selected_star.as_u8()),
                &detail,
                now_ms as i64,
            );
        }
        Some(dec)
    }

    /// Persist a `challenge_star_anomaly` audit row when a blind-launch script burst triggers.
    pub fn record_blind_launch_anomaly_audit(
        &self,
        db: &Database,
        account_id: u64,
        char_id: u64,
        kind: DialogueChallengeKind,
        star: Option<ChallengeStar>,
        now_ms: u64,
    ) {
        let star_u8 = star.map_or(0, ChallengeStar::as_u8);
        let score = self.account_risk_points(account_id);
        let detail = format!(
            r#"{{"rule":"ChallengeStarBlindLaunchBurst","challenge_kind":"{}","selected_star":{},"risk_score_after":{}}}"#,
            kind.code(),
            star_u8,
            score
        );
        let _ = persist_challenge_star_anomaly_audit(
            db,
            char_id,
            i64::from(star_u8),
            &detail,
            now_ms as i64,
        );
    }

    /// Query accumulated risk points for an account (used by admin telemetry & security tests).
    pub fn account_risk_points(&self, account_id: u64) -> u32 {
        self.risk
            .lock()
            .unwrap()
            .get(&account_id)
            .map_or(0, |s| s.score)
    }

    pub fn recent_audit_events(&self, limit: usize) -> Vec<AuditEventRecord> {
        let ring = self.audit_ring.lock().unwrap();
        ring.iter().rev().take(limit).cloned().collect()
    }

    pub fn total_audit_events(&self) -> usize {
        self.audit_ring.lock().unwrap().len()
    }

    fn apply_findings(
        &self,
        account_id: u64,
        char_id: Option<u64>,
        findings: &[RuleFinding],
        now_ms: u64,
        mode: ShieldPolicyMode,
        client_kind: ShieldClientKind,
    ) -> PolicyDecision {
        let mut rmap = self.risk.lock().unwrap();
        let prev = rmap.get(&account_id).copied().unwrap_or_default();
        let (next, dec) = evaluate_risk_policy(
            prev,
            account_id,
            char_id,
            findings,
            now_ms,
            mode,
            client_kind,
            &self.risk_cfg,
        );
        rmap.insert(account_id, next);
        drop(rmap);

        if !dec.audit_records.is_empty() {
            let mut ring = self.audit_ring.lock().unwrap();
            let sink = self.audit_sink.lock().unwrap().clone();
            for rec in &dec.audit_records {
                if ring.len() >= MAX_AUDIT_RING {
                    ring.pop_front();
                }
                ring.push_back(rec.clone());
                if let Some(ref tx) = sink {
                    let _ = tx.try_send(rec.clone());
                }
            }
        }
        dec
    }
}

fn verdict_from_policy_decision(dec: &PolicyDecision) -> PreDispatchVerdict {
    match dec.external_code {
        DesensitizedExternalCode::Ok => PreDispatchVerdict::Allow,
        DesensitizedExternalCode::RateLimited => {
            PreDispatchVerdict::Reject(GameErrorCode::RateLimited)
        }
        DesensitizedExternalCode::BadRequest => {
            PreDispatchVerdict::Reject(GameErrorCode::BadRequest)
        }
        DesensitizedExternalCode::SessionInvalidated => {
            PreDispatchVerdict::Kick(GameErrorCode::SessionInvalidated)
        }
    }
}

fn persist_challenge_star_anomaly_audit(
    db: &Database,
    char_id: u64,
    entity_id: i64,
    detail_json: &str,
    now_ms: i64,
) -> Result<(), crate::db::DbError> {
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('challenge_star_anomaly', ?1, ?2, ?3, ?4)",
            params![char_id as i64, entity_id, detail_json, now_ms],
        )?;
        Ok(())
    })
}
