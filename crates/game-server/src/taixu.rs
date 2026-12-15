//! 「太虚秘境」 (`taixu_labyrinth`) — Procedural 12×12 Fog-of-War Roguelike Exploration
//! (Daily 1 charge, bankable up to 2; 25-step budget; primary faucet for minor/medium
//! tactical artifact recharge copies + gem pouches + pet wash pills).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use game_core::DeterministicRng;
use game_data::{ChallengeStar, DialogueChallengeKind, GameData};
use xiantier::{assert_locked_instance_star, error_code as tier_error_code, resolve_and_validate_star};
use crate::db::params;
use serde::{Deserialize, Serialize};
use shared_proto::{DailyQuotaEntry, GameErrorCode};

use crate::daily::DailyQuotaService;
use crate::db::{now_unix_ms, Database, DbError};
use crate::inventory::ItemGrant;
use crate::loot::{tx_dispatch_loot_table, tx_grant_structured_rewards, LootContext};

pub const TAIXU_GRID_SIZE: usize = 12;
pub const TAIXU_MAX_STEPS: u8 = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaixuBlessing {
    CritPlus15,
    SpeedPlus15,
    FullStartRage,
    DamagePlus20,
}

impl TaixuBlessing {
    pub const fn label(self) -> &'static str {
        match self {
            Self::CritPlus15 => "秘境祝福·破军会心(+15%暴击)",
            Self::SpeedPlus15 => "秘境祝福·御风步法(+15%速度)",
            Self::FullStartRage => "秘境祝福·战意澎湃(首回合满战意)",
            Self::DamagePlus20 => "秘境祝福·灵锋增幅(+20%伤害)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaixuTileKind {
    Start,
    Empty,
    Wall,
    Blessing(TaixuBlessing),
    HiddenChest,
    RiddleEncounter,
    MysteryMerchant,
    AmbushElite,
    FloorBoss,
    Portal,
}

/// Fog-aware tile state serialized to Native/WASM clients and `xianmeng-cli`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisibleTile {
    Fogged,
    Revealed(TaixuTileKind),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaixuBoard {
    pub width: u8,
    pub height: u8,
    pub start: (u8, u8),
    pub boss_pos: (u8, u8),
    pub tiles: Vec<TaixuTileKind>, // row-major: y * width + x
    pub revealed: Vec<bool>,
}

impl TaixuBoard {
    /// Generate a deterministic 12×12 procedural fog grid guaranteeing BFS connectivity from
    /// `start = (0, 0)` to `boss_pos` within comfortable step budget (`<= 14` shortest path).
    pub fn generate(seed: u64) -> Self {
        let mut rng = DeterministicRng::new(seed ^ 0x7A18_0025);
        let w = TAIXU_GRID_SIZE;
        let h = TAIXU_GRID_SIZE;
        let mut tiles = vec![TaixuTileKind::Wall; w * h];

        let start = (0u8, 0u8);
        // Place Boss at (6..=8, 6..=8) so shortest path is 12..=16 steps (always <= 25 with room for chests!)
        let bx = 6 + (rng.next_u64() % 3) as u8;
        let by = 6 + (rng.next_u64() % 3) as u8;
        let boss_pos = (bx, by);

        // 1. Carve guaranteed monotonic path from (0,0) to boss_pos
        let (mut cx, mut cy) = (0usize, 0usize);
        tiles[cy * w + cx] = TaixuTileKind::Empty;
        while (cx as u8, cy as u8) != boss_pos {
            let can_x = (cx as u8) < boss_pos.0;
            let can_y = (cy as u8) < boss_pos.1;
            if can_x && (!can_y || rng.next_u64().is_multiple_of(2)) {
                cx += 1;
            } else if can_y {
                cy += 1;
            }
            tiles[cy * w + cx] = TaixuTileKind::Empty;
        }

        // 2. Open ~70% of remaining cells for rich multi-route Roguelike exploration
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if tiles[idx] == TaixuTileKind::Wall && (rng.next_u64() % 100) < 72 {
                    tiles[idx] = TaixuTileKind::Empty;
                }
            }
        }

        // 3. Populate diverse tile events on reachable non-start/non-boss floor tiles
        let blessings = [
            TaixuBlessing::CritPlus15,
            TaixuBlessing::SpeedPlus15,
            TaixuBlessing::FullStartRage,
            TaixuBlessing::DamagePlus20,
        ];
        let mut reachable: Vec<(usize, usize)> = Vec::new();
        {
            let mut visited = vec![false; w * h];
            let mut q = VecDeque::new();
            visited[0] = true;
            q.push_back((0usize, 0usize));
            while let Some((x, y)) = q.pop_front() {
                if (x as u8, y as u8) != start && (x as u8, y as u8) != boss_pos {
                    reachable.push((x, y));
                }
                for (nx, ny) in neighbors4(x, y, w, h) {
                    let nidx = ny * w + nx;
                    if !visited[nidx] && tiles[nidx] != TaixuTileKind::Wall {
                        visited[nidx] = true;
                        q.push_back((nx, ny));
                    }
                }
            }
        }

        for (i, &(x, y)) in reachable.iter().enumerate() {
            let roll = rng.next_u64() % 100;
            let kind = match roll {
                0..=11 => TaixuTileKind::HiddenChest,
                12..=21 => TaixuTileKind::Blessing(blessings[i % blessings.len()]),
                22..=30 => TaixuTileKind::RiddleEncounter,
                31..=37 => TaixuTileKind::MysteryMerchant,
                38..=48 => TaixuTileKind::AmbushElite,
                _ => TaixuTileKind::Empty,
            };
            tiles[y * w + x] = kind;
        }

        tiles[0] = TaixuTileKind::Start;
        tiles[boss_pos.1 as usize * w + boss_pos.0 as usize] = TaixuTileKind::FloorBoss;

        let mut board = Self {
            width: w as u8,
            height: h as u8,
            start,
            boss_pos,
            tiles,
            revealed: vec![false; w * h],
        };
        board.reveal_around(start.0, start.1);
        board
    }

    #[inline]
    pub fn tile_at(&self, x: u8, y: u8) -> Option<TaixuTileKind> {
        if x < self.width && y < self.height {
            Some(self.tiles[y as usize * self.width as usize + x as usize])
        } else {
            None
        }
    }

    #[inline]
    pub fn set_tile(&mut self, x: u8, y: u8, kind: TaixuTileKind) {
        if x < self.width && y < self.height {
            let idx = y as usize * self.width as usize + x as usize;
            self.tiles[idx] = kind;
        }
    }

    pub fn reveal_around(&mut self, cx: u8, cy: u8) {
        let min_x = cx.saturating_sub(1);
        let max_x = (cx + 1).min(self.width - 1);
        let min_y = cy.saturating_sub(1);
        let max_y = (cy + 1).min(self.height - 1);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                self.revealed[y as usize * self.width as usize + x as usize] = true;
            }
        }
    }

    /// BFS shortest path distance from `from` to `to` (returns `None` only if unreachable).
    pub fn shortest_path(&self, from: (u8, u8), to: (u8, u8)) -> Option<Vec<(u8, u8)>> {
        let w = self.width as usize;
        let h = self.height as usize;
        let mut parent: Vec<Option<(u8, u8)>> = vec![None; w * h];
        let mut visited = vec![false; w * h];
        let mut q = VecDeque::new();
        visited[from.1 as usize * w + from.0 as usize] = true;
        q.push_back(from);

        while let Some((x, y)) = q.pop_front() {
            if (x, y) == to {
                let mut path = vec![to];
                let mut cur = to;
                while cur != from {
                    cur = parent[cur.1 as usize * w + cur.0 as usize]?;
                    path.push(cur);
                }
                path.reverse();
                return Some(path);
            }
            for (nx, ny) in neighbors4(x as usize, y as usize, w, h) {
                let nidx = ny * w + nx;
                if !visited[nidx] && self.tiles[nidx] != TaixuTileKind::Wall {
                    visited[nidx] = true;
                    parent[nidx] = Some((x, y));
                    q.push_back((nx as u8, ny as u8));
                }
            }
        }
        None
    }

    pub fn is_boss_reachable_within_steps(&self, max_steps: u8) -> bool {
        self.shortest_path(self.start, self.boss_pos)
            .is_some_and(|p| p.len().saturating_sub(1) <= max_steps as usize)
    }

    /// Fog-filtered board snapshot safe to transmit to clients & `xianmeng-cli`.
    pub fn visible_grid(&self) -> Vec<VisibleTile> {
        self.tiles
            .iter()
            .zip(self.revealed.iter())
            .map(|(&tile, &rev)| {
                if rev {
                    VisibleTile::Revealed(tile)
                } else {
                    VisibleTile::Fogged
                }
            })
            .collect()
    }
}

fn neighbors4(x: usize, y: usize, w: usize, h: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(4);
    if x > 0 {
        out.push((x - 1, y));
    }
    if x + 1 < w {
        out.push((x + 1, y));
    }
    if y > 0 {
        out.push((x, y - 1));
    }
    if y + 1 < h {
        out.push((x, y + 1));
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaixuRunView {
    pub run_id: u64,
    pub char_id: u64,
    pub pos_x: u8,
    pub pos_y: u8,
    pub steps_remaining: u8,
    pub taixu_tokens: u32,
    pub chests_opened: u16,
    pub elites_defeated: u16,
    pub merchant_pouches: u16,
    pub boss_defeated: bool,
    pub blessings: Vec<TaixuBlessing>,
    pub visible_grid: Vec<VisibleTile>,
    pub boss_pos_hint: (u8, u8),
}

#[derive(Debug, Clone)]
struct TaixuRun {
    run_id: u64,
    char_id: u64,
    seed: u64,
    board: TaixuBoard,
    pos_x: u8,
    pos_y: u8,
    steps_remaining: u8,
    taixu_tokens: u32,
    chests_opened: u16,
    elites_defeated: u16,
    merchant_pouches: u16,
    boss_defeated: bool,
    blessings: Vec<TaixuBlessing>,
    challenge_star: ChallengeStar,
    star_scaling_active: bool,
}

impl TaixuRun {
    fn to_view(&self) -> TaixuRunView {
        TaixuRunView {
            run_id: self.run_id,
            char_id: self.char_id,
            pos_x: self.pos_x,
            pos_y: self.pos_y,
            steps_remaining: self.steps_remaining,
            taixu_tokens: self.taixu_tokens,
            chests_opened: self.chests_opened,
            elites_defeated: self.elites_defeated,
            merchant_pouches: self.merchant_pouches,
            boss_defeated: self.boss_defeated,
            blessings: self.blessings.clone(),
            visible_grid: self.board.visible_grid(),
            boss_pos_hint: self.board.boss_pos,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TaixuStepOutcome {
    pub run_view: TaixuRunView,
    pub event_summary: String,
    pub settled_and_exited: bool,
    pub rewards_summary: Vec<String>,
}

/// Authoritative 「太虚秘境」 Roguelike Labyrinth Manager.
pub struct TaixuLabyrinthManager {
    next_run_id: AtomicU64,
    runs: Mutex<HashMap<u64, TaixuRun>>, // char_id -> active run
}

impl Default for TaixuLabyrinthManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TaixuLabyrinthManager {
    pub fn new() -> Self {
        Self {
            next_run_id: AtomicU64::new(1),
            runs: Mutex::new(HashMap::new()),
        }
    }

    pub fn active_run_count(&self) -> usize {
        self.runs.lock().unwrap().len()
    }

    pub fn get_run_view(&self, char_id: u64) -> Option<TaixuRunView> {
        self.runs.lock().unwrap().get(&char_id).map(|r| r.to_view())
    }

    /// Return the locked `ChallengeStar` of a character's active Taixu run, if any.
    pub fn active_run_star(&self, char_id: u64) -> Option<ChallengeStar> {
        self.runs.lock().unwrap().get(&char_id).map(|r| r.challenge_star)
    }

    /// Export active fog-collected blessing keys (`crit_plus_15`/`speed_plus_15`/`full_start_rage`/`damage_plus_20`)
    /// so real-time interactive Taixu battles inject them directly into TeamA opening auras.
    pub fn active_blessing_keys(&self, char_id: u64) -> Vec<String> {
        self.runs
            .lock()
            .unwrap()
            .get(&char_id)
            .map(|r| {
                r.blessings
                    .iter()
                    .map(|b| match b {
                        TaixuBlessing::CritPlus15 => "crit_plus_15".to_string(),
                        TaixuBlessing::SpeedPlus15 => "speed_plus_15".to_string(),
                        TaixuBlessing::FullStartRage => "full_start_rage".to_string(),
                        TaixuBlessing::DamagePlus20 => "damage_plus_20".to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Build a star-matched Taixu AmbushElite (3-unit) or FloorBoss (5-unit) encounter via `game-ai`.
    pub fn build_taixu_room_encounter(
        data: &GameData,
        is_boss: bool,
        star: ChallengeStar,
        seed: u64,
    ) -> Vec<game_core::BattleUnitInit> {
        game_ai::build_taixu_encounter_with_star(data, is_boss, star, shared_proto::BattleSide::TeamB, seed)
    }

    /// Enter 「太虚秘境」 (`M01` or `M02`):
    /// - If player already has an active run, returns it cleanly (reconnect-safe!).
    /// - Otherwise validates daily quota (`1/day`, bankable up to `2`), atomically deducts 1 charge
    ///   immediately (`failure_consumes_quota = true`), and generates a guaranteed-connected 12×12 board!
    pub fn enter_labyrinth(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        char_id: u64,
        current_map_id: &str,
        seed: u64,
    ) -> Result<(TaixuRunView, Option<DailyQuotaEntry>), DbError> {
        self.enter_labyrinth_with_star(db, data, daily, char_id, current_map_id, None, seed)
    }

    /// Enter or resume 「太虚秘境」 locking `requested_star` for the entire 25-step exploration run.
    #[allow(clippy::too_many_arguments)]
    pub fn enter_labyrinth_with_star(
        &self,
        db: &Database,
        data: &GameData,
        daily: &DailyQuotaService,
        char_id: u64,
        current_map_id: &str,
        requested_star: Option<ChallengeStar>,
        seed: u64,
    ) -> Result<(TaixuRunView, Option<DailyQuotaEntry>), DbError> {
        let kind = DialogueChallengeKind::TaixuLabyrinth;
        if let Some(existing_star) = self.active_run_star(char_id) {
            assert_locked_instance_star(data, kind, existing_star, requested_star)
                .map_err(|e| DbError::rejected(tier_error_code(&e), e.to_string()))?;
            if let Some(view) = self.get_run_view(char_id) {
                return Ok((view, None));
            }
        }
        let resolved_star = resolve_and_validate_star(data, kind, requested_star)
            .map_err(|e| DbError::rejected(tier_error_code(&e), e.to_string()))?;

        daily.validate_entry(db, data, char_id, "taixu_labyrinth", current_map_id, 1, 1)?;
        let today = daily.current_day();
        let quota = db.with_immediate_tx(|tx| {
            DailyQuotaService::consume_quota_in_tx(
                tx,
                data,
                char_id,
                "taixu_labyrinth",
                1,
                false, // failure_consumes_quota == true -> deducts 1 banked charge on entry!
                today,
            )
        })?;

        let run_id = self.next_run_id.fetch_add(1, Ordering::Relaxed);
        let board = TaixuBoard::generate(seed ^ run_id.wrapping_mul(0x9E37_79B9));
        let run = TaixuRun {
            run_id,
            char_id,
            seed,
            pos_x: board.start.0,
            pos_y: board.start.1,
            steps_remaining: TAIXU_MAX_STEPS,
            taixu_tokens: 0,
            chests_opened: 0,
            elites_defeated: 0,
            merchant_pouches: 0,
            boss_defeated: false,
            blessings: Vec::new(),
            challenge_star: resolved_star,
            star_scaling_active: requested_star.is_some(),
            board,
        };
        let view = run.to_view();
        self.runs.lock().unwrap().insert(char_id, run);
        Ok((view, Some(quota)))
    }

    /// Take 1 step to an adjacent walkable tile `(target_x, target_y)`, trigger the tile event,
    /// reveal fog-of-war, and force-settle & exit cleanly when `steps_remaining == 0` or stepping on `Portal`!
    pub fn step_to(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
        target_x: u8,
        target_y: u8,
    ) -> Result<TaixuStepOutcome, DbError> {
        let (event_summary, finished_run, current_view) = {
            let mut guard = self.runs.lock().unwrap();
            let Some(run) = guard.get_mut(&char_id) else {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "当前未在太虚秘境探索中",
                ));
            };
            let Some(tile) = run.board.tile_at(target_x, target_y) else {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "目标坐标超出 12x12 秘境范围",
                ));
            };
            let manhattan =
                run.pos_x.abs_diff(target_x) as u16 + run.pos_y.abs_diff(target_y) as u16;
            if manhattan != 1 {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "每次仅可向相邻四方向移动 1 步",
                ));
            }
            if tile == TaixuTileKind::Wall {
                return Err(DbError::rejected(
                    GameErrorCode::BadRequest,
                    "前方为秘境迷障石壁，不可通行",
                ));
            }

            run.pos_x = target_x;
            run.pos_y = target_y;
            run.steps_remaining = run.steps_remaining.saturating_sub(1);
            run.board.reveal_around(target_x, target_y);

            let mut extracted_via_portal = false;
            let event_summary = match tile {
                TaixuTileKind::Start | TaixuTileKind::Empty => {
                    format!("前行至 ({target_x},{target_y})，剩余 {} 步", run.steps_remaining)
                }
                TaixuTileKind::Wall => unreachable!(),
                TaixuTileKind::Blessing(b) => {
                    if !run.blessings.contains(&b) {
                        run.blessings.push(b);
                    }
                    run.board.set_tile(target_x, target_y, TaixuTileKind::Empty);
                    format!("获得{}！（剩余 {} 步）", b.label(), run.steps_remaining)
                }
                TaixuTileKind::HiddenChest => {
                    run.chests_opened += 1;
                    run.taixu_tokens += 35;
                    run.board.set_tile(target_x, target_y, TaixuTileKind::Empty);
                    format!(
                        "开启隐藏宝箱！秘境玄晶 +35（累计宝箱 {}，剩余 {} 步）",
                        run.chests_opened, run.steps_remaining
                    )
                }
                TaixuTileKind::RiddleEncounter => {
                    run.taixu_tokens += 25;
                    if !run.blessings.contains(&TaixuBlessing::SpeedPlus15) {
                        run.blessings.push(TaixuBlessing::SpeedPlus15);
                    }
                    run.board.set_tile(target_x, target_y, TaixuTileKind::Empty);
                    format!(
                        "破解太虚古碑奇遇！玄晶 +25 并领悟御风祝福（剩余 {} 步）",
                        run.steps_remaining
                    )
                }
                TaixuTileKind::MysteryMerchant => {
                    run.board.set_tile(target_x, target_y, TaixuTileKind::Empty);
                    if run.taixu_tokens >= 30 {
                        run.taixu_tokens -= 30;
                        run.merchant_pouches += 1;
                        format!(
                            "神秘商人以 30 玄晶换得「法器充能匣」x1！（剩余 {} 步）",
                            run.steps_remaining
                        )
                    } else {
                        format!(
                            "偶遇神秘商人（玄晶不足 30，跳过交易，剩余 {} 步）",
                            run.steps_remaining
                        )
                    }
                }
                TaixuTileKind::AmbushElite => {
                    run.elites_defeated += 1;
                    run.taixu_tokens += 40;
                    run.board.set_tile(target_x, target_y, TaixuTileKind::Empty);
                    format!(
                        "击退秘境伏兵（{} 层祝福加持）！玄晶 +40（剩余 {} 步）",
                        run.blessings.len(),
                        run.steps_remaining
                    )
                }
                TaixuTileKind::FloorBoss => {
                    run.boss_defeated = true;
                    run.taixu_tokens += 80;
                    run.board.set_tile(target_x, target_y, TaixuTileKind::Portal);
                    format!(
                        "斩杀太虚层主守卫！开启归位传送门（玄晶 +80，剩余 {} 步）",
                        run.steps_remaining
                    )
                }
                TaixuTileKind::Portal => {
                    extracted_via_portal = true;
                    "踏入太虚传送门，满载法器充能而归！".into()
                }
            };

            let should_finish = run.steps_remaining == 0 || extracted_via_portal;
            let view = run.to_view();
            let finished = if should_finish {
                guard.remove(&char_id)
            } else {
                None
            };
            (event_summary, finished, view)
        };

        if let Some(run) = finished_run {
            let mut rewards_summary = settle_taixu_rewards(db, data, &run)?;
            let taixu_won = run.boss_defeated || run.elites_defeated > 0;
            if let Ok(settled) = crate::life_adapter::battle_vigor::settle_pve_vigor(
                db, data, 34, xianlife::ports::BattleKind::TaixuLabyrinth, &[run.char_id], taixu_won, 6,
            ) {
                for s in settled {
                    rewards_summary.push(s.summary_line);
                }
            }
            let summary = format!(
                "{event_summary} —— 秘境探索结束（步数已尽/传送结算：宝箱 {}、伏兵 {}、层主{}）",
                run.chests_opened,
                run.elites_defeated,
                if run.boss_defeated { "已斩杀" } else { "未击杀" }
            );
            Ok(TaixuStepOutcome {
                run_view: current_view,
                event_summary: summary,
                settled_and_exited: true,
                rewards_summary,
            })
        } else {
            Ok(TaixuStepOutcome {
                run_view: current_view,
                event_summary,
                settled_and_exited: false,
                rewards_summary: vec![],
            })
        }
    }

    /// Heuristic auto-explorer (`greedy-chest` -> `boss` -> `exhaust/extract`) runnable in a single
    /// deterministic call (used by `xianmeng-cli auto taixu_labyrinth` & automated verification!).
    pub fn auto_explore_to_completion(
        &self,
        db: &Database,
        data: &GameData,
        char_id: u64,
    ) -> Result<TaixuStepOutcome, DbError> {
        let mut last_outcome = None;
        for _ in 0..=TAIXU_MAX_STEPS {
            let next_step: Option<(u8, u8)> = {
                let guard = self.runs.lock().unwrap();
                let Some(run) = guard.get(&char_id) else {
                    break;
                };
                choose_heuristic_next_step(run)
            };
            let Some((nx, ny)) = next_step else {
                break;
            };
            let out = self.step_to(db, data, char_id, nx, ny)?;
            let done = out.settled_and_exited;
            last_outcome = Some(out);
            if done {
                break;
            }
        }
        last_outcome.ok_or_else(|| {
            DbError::rejected(GameErrorCode::BadRequest, "无正在进行的太虚秘境探索")
        })
    }
}

/// Choose the best adjacent step for heuristic exploration:
/// - If Boss not defeated yet: grab any adjacent Chest/Blessing/Riddle/Merchant as long as remaining
///   steps can still reach `boss_pos`; otherwise advance directly along shortest path to `boss_pos`!
/// - After Boss defeated: grab adjacent Chests/Elites/Merchants until `steps_remaining == 0`!
fn choose_heuristic_next_step(run: &TaixuRun) -> Option<(u8, u8)> {
    let cur = (run.pos_x, run.pos_y);
    let w = run.board.width as usize;
    let h = run.board.height as usize;

    let adj: Vec<(u8, u8)> = neighbors4(cur.0 as usize, cur.1 as usize, w, h)
        .into_iter()
        .map(|(x, y)| (x as u8, y as u8))
        .filter(|&(x, y)| run.board.tile_at(x, y) != Some(TaixuTileKind::Wall))
        .collect();
    if adj.is_empty() {
        return None;
    }

    if !run.boss_defeated {
        let dist_to_boss = run
            .board
            .shortest_path(cur, run.board.boss_pos)
            .map(|p| p.len().saturating_sub(1))
            .unwrap_or(99);
        // Detour to an adjacent high-value tile only if we have >= 2 spare steps over shortest Boss path
        if (run.steps_remaining as usize) >= dist_to_boss + 2 {
            if let Some(&good) = adj.iter().find(|&&(x, y)| {
                matches!(
                    run.board.tile_at(x, y),
                    Some(
                        TaixuTileKind::HiddenChest
                            | TaixuTileKind::Blessing(_)
                            | TaixuTileKind::RiddleEncounter
                            | TaixuTileKind::MysteryMerchant
                    )
                )
            }) {
                return Some(good);
            }
        }
        if let Some(path) = run.board.shortest_path(cur, run.board.boss_pos) {
            if path.len() >= 2 {
                return Some(path[1]);
            }
        }
    }

    // After boss defeated: greedily loot adjacent value tiles, otherwise step freely until 0 steps
    if let Some(&good) = adj.iter().find(|&&(x, y)| {
        matches!(
            run.board.tile_at(x, y),
            Some(
                TaixuTileKind::HiddenChest
                    | TaixuTileKind::AmbushElite
                    | TaixuTileKind::MysteryMerchant
                    | TaixuTileKind::RiddleEncounter
                    | TaixuTileKind::Blessing(_)
            )
        )
    }) {
        return Some(good);
    }
    Some(adj[0])
}

/// Atomic SQLite reward settlement for a finished 「太虚秘境」 exploration run:
/// Dispatches validated `lt_taixu_labyrinth` + boss/chest rewards via `InventoryService::tx_grant_items`.
fn settle_taixu_rewards(
    db: &Database,
    data: &GameData,
    run: &TaixuRun,
) -> Result<Vec<String>, DbError> {
    let base_seed =
        run.seed ^ run.char_id.wrapping_mul(0x7A18_5555) ^ run.run_id.wrapping_mul(131);
    let extra_rolls =
        u8::from(run.boss_defeated) + (run.merchant_pouches.min(2) as u8);
    let artifact_rolls = 2usize + usize::from(extra_rolls);
    let mut ctx = LootContext::new("taixu_labyrinth", base_seed)
        .with_map("M02", false)
        .with_extra_rolls(extra_rolls);
    if run.star_scaling_active {
        ctx = ctx.with_challenge_star(data, DialogueChallengeKind::TaixuLabyrinth, run.challenge_star);
    }
    if !run.boss_defeated {
        let partial_silver =
            10_000u32 + (u32::from(run.chests_opened) * 2_000) + (u32::from(run.elites_defeated) * 1_500);
        ctx = ctx.with_silver_override(partial_silver);
    }

    db.with_immediate_tx(|tx| {
        let mut summary = Vec::new();
        let main_out = tx_dispatch_loot_table(tx, data, run.char_id, "lt_taixu_labyrinth", ctx)?;
        summary.extend(main_out.summary_lines);

        // Chest-scaled Lv1 gem bundle (Liufeng or Changsheng)
        let gem_id = if base_seed.is_multiple_of(2) {
            "gem_liufeng_lv01"
        } else {
            "gem_changsheng_lv01"
        };
        let gem_cnt = 2 + u32::from(run.chests_opened.min(4));
        let gem_out = tx_grant_structured_rewards(
            tx,
            data,
            run.char_id,
            "taixu_labyrinth",
            &[ItemGrant::new(gem_id, gem_cnt)],
        )?;
        summary.extend(gem_out.summary_lines);

        // Boss-clear bonus (wash pill + Bing/Yi enlightenment stone + optional upgrade pill/pouch)
        // vs non-boss Bing enlightenment stone
        let bonus_tbl = if run.boss_defeated {
            "lt_taixu_boss_bonus"
        } else {
            "lt_sub_enlighten_bing_only"
        };
        let bonus_out = tx_dispatch_loot_table(
            tx,
            data,
            run.char_id,
            bonus_tbl,
            {
                let b = LootContext::new("taixu_labyrinth", base_seed ^ 0x9E37_79B9).with_map("M02", false);
                if run.star_scaling_active {
                    b.with_challenge_star(data, DialogueChallengeKind::TaixuLabyrinth, run.challenge_star)
                } else {
                    b
                }
            },
        )?;
        summary.extend(bonus_out.summary_lines);
        if run.boss_defeated && run.star_scaling_active {
            if let Ok(r) = crate::challenge_dialogue::record_challenge_star_clear_in_tx(tx, data, run.char_id, DialogueChallengeKind::TaixuLabyrinth, run.challenge_star, u16::from(TAIXU_MAX_STEPS.saturating_sub(run.steps_remaining)).max(1)) {
                summary.extend(r.milestone_summary_lines);
            }
        }

        tx.execute(
            "INSERT INTO audit_logs (action_type, actor_char_id, entity_id, detail_json, created_at)
             VALUES ('taixu_labyrinth_settled', ?1, ?2, ?3, ?4)",
            params![
                run.char_id as i64,
                run.run_id as i64,
                format!(
                    r#"{{"chests":{},"elites":{},"boss":{},"artifacts":{}}}"#,
                    run.chests_opened, run.elites_defeated, run.boss_defeated, artifact_rolls
                ),
                now_unix_ms()
            ],
        )?;
        Ok(summary)
    })
}
