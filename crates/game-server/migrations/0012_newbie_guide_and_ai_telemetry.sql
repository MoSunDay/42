-- Schema v12: XianGuide authoritative newbie-guide progression, idempotent step audit logs,
-- and PII-free three-modality AI training telemetry tables (macro trajectories & combat DPO pairs).

CREATE TABLE IF NOT EXISTS character_guide_progress (
    char_id INTEGER PRIMARY KEY REFERENCES characters(char_id),
    mode TEXT NOT NULL CHECK(mode IN ('active', 'optional_banner', 'skipped', 'graduated')),
    current_step_id TEXT NULL,
    replay_chapter_id TEXT NULL,
    satisfied_predicates_json TEXT NOT NULL DEFAULT '[]',
    pre_satisfied_steps_json TEXT NOT NULL DEFAULT '[]',
    completed_steps_json TEXT NOT NULL DEFAULT '[]',
    claimed_steps_json TEXT NOT NULL DEFAULT '[]',
    claimed_kits_json TEXT NOT NULL DEFAULT '[]',
    passed_quizzes_json TEXT NOT NULL DEFAULT '[]',
    quiz_history_json TEXT NOT NULL DEFAULT '[]',
    guide_schema_version INTEGER NOT NULL DEFAULT 1 CHECK(guide_schema_version >= 1),
    started_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0,
    graduated_at INTEGER NULL,
    version INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_guide_progress_mode
    ON character_guide_progress(mode, updated_at DESC);

CREATE TABLE IF NOT EXISTS character_guide_step_logs (
    log_id INTEGER PRIMARY KEY AUTOINCREMENT,
    char_id INTEGER NOT NULL REFERENCES characters(char_id),
    step_id TEXT NOT NULL,
    event_kind TEXT NOT NULL CHECK(
        event_kind IN (
            'step_unlocked',
            'tip_acknowledged',
            'quiz_submitted',
            'step_pre_satisfied',
            'step_completed',
            'step_backfilled_completed',
            'reward_claimed',
            'starter_kit_granted',
            'guide_skipped',
            'chapter_replayed',
            'guide_graduated'
        )
    ),
    dwell_ms INTEGER NOT NULL DEFAULT 0 CHECK(dwell_ms >= 0),
    hint_opened INTEGER NOT NULL DEFAULT 0 CHECK(hint_opened IN (0, 1)),
    payload_json TEXT NOT NULL DEFAULT '{}',
    created_at INTEGER NOT NULL,
    UNIQUE(char_id, step_id, event_kind)
);

CREATE INDEX IF NOT EXISTS idx_guide_step_logs_char
    ON character_guide_step_logs(char_id, created_at DESC);

-- Modality A: Macro out-of-battle progression trajectories (strictly zero PII / zero char_id)
CREATE TABLE IF NOT EXISTS ai_guide_trajectories (
    traj_id INTEGER PRIMARY KEY AUTOINCREMENT,
    schema_version INTEGER NOT NULL CHECK(schema_version >= 1),
    game_data_sha256 TEXT NOT NULL,
    anon_player_id TEXT NOT NULL CHECK(length(anon_player_id) = 64),
    split_bucket TEXT NOT NULL CHECK(split_bucket IN ('train', 'val', 'test')),
    source_kind TEXT NOT NULL CHECK(
        source_kind IN ('human_organic', 'human_veteran_replay', 'agent_fleet_persona', 'oracle_synthetic')
    ),
    guide_step_id TEXT NOT NULL,
    obs_snapshot_json TEXT NOT NULL,
    legal_actions_json TEXT NOT NULL,
    chosen_action_json TEXT NOT NULL,
    decision_latency_ms INTEGER NOT NULL DEFAULT 0 CHECK(decision_latency_ms >= 0),
    hint_opened INTEGER NOT NULL DEFAULT 0 CHECK(hint_opened IN (0, 1)),
    post_obs_delta_json TEXT NOT NULL,
    shaped_reward REAL NOT NULL,
    quality_flag TEXT NOT NULL DEFAULT 'clean' CHECK(
        quality_flag IN ('clean', 'blind_skip', 'risk_flagged', 'incomplete')
    ),
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_ai_guide_traj_split_source
    ON ai_guide_trajectories(split_bucket, source_kind, quality_flag, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_ai_guide_traj_anon
    ON ai_guide_trajectories(anon_player_id, created_at ASC);

-- Modality B: Combat tutorial tensors & TacticalOracle DPO preference pairs (zero PII)
CREATE TABLE IF NOT EXISTS ai_guide_combat_pairs (
    pair_id INTEGER PRIMARY KEY AUTOINCREMENT,
    tokenizer_schema_version INTEGER NOT NULL CHECK(tokenizer_schema_version >= 1),
    game_data_sha256 TEXT NOT NULL,
    anon_player_id TEXT NOT NULL CHECK(length(anon_player_id) = 64),
    split_bucket TEXT NOT NULL CHECK(split_bucket IN ('train', 'val', 'test')),
    source_kind TEXT NOT NULL CHECK(
        source_kind IN ('human_organic', 'human_veteran_replay', 'agent_fleet_persona', 'oracle_synthetic')
    ),
    battle_kind TEXT NOT NULL,
    drill_id TEXT NULL,
    turn INTEGER NOT NULL CHECK(turn >= 1),
    obs_tensors_json TEXT NOT NULL,
    player_action_json TEXT NOT NULL,
    oracle_policy_json TEXT NOT NULL,
    oracle_value_v REAL NOT NULL,
    regret_delta_v_pct REAL NOT NULL,
    decision_grade TEXT NOT NULL CHECK(decision_grade IN ('optimal', 'good', 'mistake', 'blunder')),
    dpo_pair_json TEXT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_ai_guide_combat_split_grade
    ON ai_guide_combat_pairs(split_bucket, source_kind, decision_grade, created_at DESC);
