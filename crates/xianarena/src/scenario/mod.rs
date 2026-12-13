//! Declarative TOML experiment scenarios, 12 built-in combat presets,
//! mirror-swap / Common Random Numbers (CRN) fair pairing, and JSON + Markdown report export.

use std::fs;
use std::path::Path;

use game_ai::{CombatProfile, StarMansionFormation};
use game_data::{ClassId, GameData};
use serde::{Deserialize, Serialize};
use shared_proto::{BattleContext, BattleSide};
use thiserror::Error;

use crate::arena::{run_batch_10v10, ArenaError, ArenaMatchConfig};
use crate::loadout::{GearTierPreset, HeroLoadoutSpec, TeamCompPreset};
use crate::opponents::PolicySpec;
use crate::telemetry::{ArenaBatchReport, SingleBattleTelemetry};

#[derive(Debug, Error)]
pub enum ScenarioError {
    #[error("scenario '{0}' not found as built-in preset or file path")]
    NotFound(String),
    #[error("I/O error reading/writing scenario artifacts: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML parse error in scenario file: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("arena execution error: {0}")]
    Arena(#[from] ArenaError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScenarioContextSpec {
    GuildWar {
        #[serde(default = "default_war_epoch")]
        war_epoch: u32,
        #[serde(default = "default_pvp_map")]
        map_id: String,
    },
    PvpWild {
        #[serde(default = "default_pvp_map")]
        map_id: String,
    },
    PveActivity {
        activity_id: String,
        #[serde(default = "default_stage")]
        stage: u8,
    },
}

fn default_war_epoch() -> u32 {
    1
}
fn default_pvp_map() -> String {
    "M06".into()
}
fn default_stage() -> u8 {
    1
}

impl ScenarioContextSpec {
    pub fn to_battle_context(&self) -> BattleContext {
        match self {
            Self::GuildWar { war_epoch, map_id } => BattleContext::GuildWar {
                war_epoch: *war_epoch,
                map_id: map_id.clone(),
            },
            Self::PvpWild { map_id } => BattleContext::PvpWild {
                map_id: map_id.clone(),
            },
            Self::PveActivity { activity_id, stage } => BattleContext::PveActivity {
                activity_id: activity_id.clone(),
                stage: *stage,
            },
        }
    }
}

/// Declarative team roster definition for a scenario side.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TeamTemplateSpec {
    /// Fixed 5-hero preset composition at a gear tier.
    Preset {
        comp: TeamCompPreset,
        tier: GearTierPreset,
    },
    /// Symmetrically rotate across multiple compositions across match indices.
    CompRotation {
        comps: Vec<TeamCompPreset>,
        tier: GearTierPreset,
    },
    /// Explicit custom hero-by-hero loadouts (full control over pets, enlightenment, talents, artifacts).
    Custom { heroes: Vec<HeroLoadoutSpec> },
}

impl TeamTemplateSpec {
    pub fn materialize(&self, rotation_idx: usize) -> Vec<HeroLoadoutSpec> {
        match self {
            Self::Preset { comp, tier } => comp.build_team_specs(*tier),
            Self::CompRotation { comps, tier } => {
                if comps.is_empty() {
                    TeamCompPreset::FlexLingxu.build_team_specs(*tier)
                } else {
                    comps[rotation_idx % comps.len()].build_team_specs(*tier)
                }
            }
            Self::Custom { heroes } => heroes.clone(),
        }
    }
}

/// Complete declarative 10v10 experiment scenario (loadable from TOML or built-in registry).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub context: ScenarioContextSpec,
    #[serde(default = "default_max_turns")]
    pub max_turns: u16,
    #[serde(default = "default_battles")]
    pub default_battles: usize,
    #[serde(default = "default_seed")]
    pub base_seed: u64,
    /// When true, pairs consecutive battles `(2k, 2k+1)` with swapped sides under CRN seeds so
    /// `spec_a_winrate_pct` removes any first-slot / TeamA ordering bias.
    #[serde(default = "default_true")]
    pub mirror_swap: bool,
    #[serde(default = "default_verify_replays")]
    pub verify_replays: usize,
    pub team_a: TeamTemplateSpec,
    pub team_b: TeamTemplateSpec,
    pub policy_a: PolicySpec,
    pub policy_b: PolicySpec,
}

fn default_max_turns() -> u16 {
    28
}
fn default_battles() -> usize {
    32
}
fn default_seed() -> u64 {
    2026_1210
}
fn default_true() -> bool {
    true
}
fn default_verify_replays() -> usize {
    2
}

/// Result summary for a completed scenario execution (with side-debiased SpecA vs SpecB winrate).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioRunReport {
    pub scenario_id: String,
    pub scenario_name: String,
    pub description: String,
    pub mirror_swap: bool,
    pub base_seed: u64,
    pub policy_a: String,
    pub policy_b: String,
    pub spec_a_wins: usize,
    pub spec_b_wins: usize,
    pub draws: usize,
    pub spec_a_winrate_pct: f64,
    pub batch: ArenaBatchReport,
}

impl ScenarioRunReport {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!("# XianArena 场景报告：{}\n\n", self.scenario_name));
        md.push_str(&format!("- **Scenario ID**: `{}`\n", self.scenario_id));
        md.push_str(&format!("- **说明**: {}\n", self.description));
        md.push_str(&format!(
            "- **策略对抗**: `SpecA = {}` vs `SpecB = {}` | **镜像对称 CRN**: `{}` | **Base Seed**: `{}`\n",
            self.policy_a, self.policy_b, self.mirror_swap, self.base_seed
        ));
        md.push_str(&format!(
            "- **结果总览**: 模拟 **{}** 场 | SpecA 胜 **{}** / SpecB 胜 **{}** / 平 **{}** | **SpecA 胜率 {:.2}%**\n\n",
            self.batch.battles_simulated,
            self.spec_a_wins,
            self.spec_b_wins,
            self.draws,
            self.spec_a_winrate_pct,
        ));
        md.push_str("## 核心战斗节奏与资源遥测\n\n");
        md.push_str("| 指标 | 数值 |\n| :--- | :---: |\n");
        md.push_str(&format!("| 平均回合数 | {:.2} |\n", self.batch.avg_turns));
        md.push_str(&format!(
            "| 平均首杀回合 | T{:.2} |\n",
            self.batch.avg_first_kill_turn
        ));
        md.push_str(&format!(
            "| 逆转翻盘率 (落后≥2人翻盘) | {:.2}% |\n",
            self.batch.comeback_rate_pct
        ));
        md.push_str(&format!(
            "| 场均人物技能 / 召唤兽技能 | {:.1} / {:.1} |\n",
            self.batch.avg_hero_skills_per_battle, self.batch.avg_pet_skills_per_battle
        ));
        md.push_str(&format!(
            "| 场均法器施放 / 药品使用 (药抗触发) | {:.1} / {:.1} ({:.2}) |\n",
            self.batch.avg_artifacts_per_battle,
            self.batch.avg_medicines_per_battle,
            self.batch.avg_medicine_resistance_triggers
        ));
        md.push_str(&format!(
            "| 场均战内召唤 / 神佑复生触发 | {:.2} / {:.2} |\n",
            self.batch.avg_in_battle_pet_summons, self.batch.avg_blessed_revives_per_battle
        ));
        md.push_str(&format!(
            "| 召唤兽伤害占比 / 封印命中率 | {:.2}% / {:.2}% |\n",
            self.batch.avg_pet_damage_share_pct, self.batch.seal_hit_rate_pct
        ));
        md.push_str(&format!(
            "| SHA-256 回放校验通过 | {} 场 |\n",
            self.batch.replays_verified
        ));
        md
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(), ScenarioError> {
        fs::create_dir_all(out_dir)?;
        let json_path = out_dir.join(format!("{}_report.json", self.scenario_id));
        let md_path = out_dir.join(format!("{}_report.md", self.scenario_id));
        fs::write(
            json_path,
            serde_json::to_string_pretty(self).expect("serialize scenario report"),
        )?;
        fs::write(md_path, self.render_markdown())?;
        Ok(())
    }
}

/// Load a `ScenarioSpec` either by built-in preset ID or from a TOML file path on disk.
pub fn resolve_scenario(id_or_path: &str) -> Result<ScenarioSpec, ScenarioError> {
    if let Some(builtin) = builtin_scenarios().into_iter().find(|s| s.id == id_or_path) {
        return Ok(builtin);
    }
    let path = Path::new(id_or_path);
    if path.exists() {
        let raw = fs::read_to_string(path)?;
        let spec: ScenarioSpec = toml::from_str(&raw)?;
        return Ok(spec);
    }
    Err(ScenarioError::NotFound(id_or_path.to_string()))
}

/// Build the exact `ArenaMatchConfig` list (plus side-swap tracking flags) for a `ScenarioSpec`.
pub fn expand_scenario_matches(
    spec: &ScenarioSpec,
    battles_override: Option<usize>,
    seed_override: Option<u64>,
) -> (Vec<ArenaMatchConfig>, Vec<bool>) {
    let battles = battles_override.unwrap_or(spec.default_battles).max(1);
    let base_seed = seed_override.unwrap_or(spec.base_seed);
    let context = spec.context.to_battle_context();

    let mut configs = Vec::with_capacity(battles);
    let mut swapped_flags = Vec::with_capacity(battles);

    let rot_len_a = match &spec.team_a {
        TeamTemplateSpec::CompRotation { comps, .. } => comps.len().max(1),
        _ => 1,
    };
    let rot_len_b = match &spec.team_b {
        TeamTemplateSpec::CompRotation { comps, .. } => comps.len().max(1),
        _ => 1,
    };

    for i in 0..battles {
        let pair_idx = if spec.mirror_swap { i / 2 } else { i };
        let swapped = spec.mirror_swap && (i % 2 == 1);

        let idx_a = (pair_idx / rot_len_b) % rot_len_a;
        let idx_b = pair_idx % rot_len_b;

        let roster_a = spec.team_a.materialize(idx_a);
        let roster_b = spec.team_b.materialize(idx_b);

        // CRN pairing: mirrored pair `(2k, 2k+1)` shares identical base seed so RNG draws align!
        let seed = base_seed
            ^ ((pair_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            ^ 0x1010_5A5A;

        let (team_a, team_b, policy_a, policy_b) = if swapped {
            (
                roster_b,
                roster_a,
                spec.policy_b.clone(),
                spec.policy_a.clone(),
            )
        } else {
            (
                roster_a,
                roster_b,
                spec.policy_a.clone(),
                spec.policy_b.clone(),
            )
        };

        let verify = i < spec.verify_replays;
        configs.push(ArenaMatchConfig {
            battle_id: i as u64 + 1,
            seed,
            context: context.clone(),
            max_turns: spec.max_turns.max(1),
            team_a,
            team_b,
            policy_a,
            policy_b,
            record_replay: verify,
            verify_replay: verify,
        });
        swapped_flags.push(swapped);
    }

    (configs, swapped_flags)
}

/// Execute a `ScenarioSpec` in parallel via `rayon` and compute side-debiased SpecA vs SpecB stats.
pub fn run_scenario(
    data: &GameData,
    spec: &ScenarioSpec,
    battles_override: Option<usize>,
    seed_override: Option<u64>,
) -> Result<(ScenarioRunReport, Vec<SingleBattleTelemetry>), ScenarioError> {
    let base_seed = seed_override.unwrap_or(spec.base_seed);
    let (configs, swapped_flags) = expand_scenario_matches(spec, battles_override, seed_override);
    let (batch, telemetries) = run_batch_10v10(data, &configs)?;

    let mut spec_a_wins = 0usize;
    let mut spec_b_wins = 0usize;
    let mut draws = 0usize;

    for (t, &swapped) in telemetries.iter().zip(swapped_flags.iter()) {
        match (t.winner, swapped) {
            (Some(BattleSide::TeamA), false) | (Some(BattleSide::TeamB), true) => {
                spec_a_wins += 1;
            }
            (Some(BattleSide::TeamB), false) | (Some(BattleSide::TeamA), true) => {
                spec_b_wins += 1;
            }
            (None, _) => draws += 1,
        }
    }

    let decided = (spec_a_wins + spec_b_wins).max(1) as f64;
    let spec_a_winrate_pct = ((spec_a_wins as f64 / decided) * 10000.0).round() / 100.0;

    let report = ScenarioRunReport {
        scenario_id: spec.id.clone(),
        scenario_name: spec.name.clone(),
        description: spec.description.clone(),
        mirror_swap: spec.mirror_swap,
        base_seed,
        policy_a: spec.policy_a.label(),
        policy_b: spec.policy_b.label(),
        spec_a_wins,
        spec_b_wins,
        draws,
        spec_a_winrate_pct,
        batch,
    };

    Ok((report, telemetries))
}

/// 12 built-in representative 10v10 scenarios covering all core gameplay tiers, comps, and AI tiers.
pub fn builtin_scenarios() -> Vec<ScenarioSpec> {
    let four_flex = vec![
        TeamCompPreset::FlexLingxu,
        TeamCompPreset::FlexTianjian,
        TeamCompPreset::FlexXuanlei,
        TeamCompPreset::FlexJishi,
    ];

    // Custom roster for Scenario #8: Turtle revive sustain vs Fox perception corpse-camp
    let mut turtle_team = TeamCompPreset::FlexJishi.build_team_specs(GearTierPreset::SafeLv6);
    for h in &mut turtle_team {
        h.pet_roster.archetype_ids = vec![
            "pet_xuanjia_turtle".into(),
            "pet_moyu_golem".into(),
            "pet_yunling".into(),
            "pet_jiuwei_fox".into(),
            "pet_cangyuan_chi".into(),
        ];
    }
    let mut fox_camp_team =
        TeamCompPreset::FlexXuanlei.build_team_specs(GearTierPreset::SafeLv6);
    for h in &mut fox_camp_team {
        h.pet_roster.archetype_ids = vec![
            "pet_jiuwei_fox".into(),
            "pet_cangyuan_chi".into(),
            "pet_yunling".into(),
            "pet_moyu_golem".into(),
            "pet_xuanjia_turtle".into(),
        ];
    }

    vec![
        ScenarioSpec {
            id: "guild_war_safe_lv6".into(),
            name: "帮战基准 · Safe Lv6 (Grade A) 10v10 四阵循环".into(),
            description: "全安全 6 级宝石乙品套 + 2/4/6 点化 + 10 法器 + 5 宠轮换对称循环帮战".into(),
            context: ScenarioContextSpec::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            max_turns: 28,
            default_battles: 32,
            base_seed: 2026_0101,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::CompRotation {
                comps: four_flex.clone(),
                tier: GearTierPreset::SafeLv6,
            },
            team_b: TeamTemplateSpec::CompRotation {
                comps: four_flex.clone(),
                tier: GearTierPreset::SafeLv6,
            },
            policy_a: PolicySpec::UtilityGuildWar,
            policy_b: PolicySpec::UtilityGuildWar,
        },
        ScenarioSpec {
            id: "guild_war_potential_lv8".into(),
            name: "帮战主力 · Potential Lv8 (Grade S +22%) 10v10 爆发对决".into(),
            description: "激活 8 级潜能甲品套 + 甲品点化与甲品灵兽高爆发帮战对决".into(),
            context: ScenarioContextSpec::GuildWar {
                war_epoch: 2,
                map_id: "M10".into(),
            },
            max_turns: 28,
            default_battles: 32,
            base_seed: 2026_0102,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::CompRotation {
                comps: four_flex.clone(),
                tier: GearTierPreset::PotentialLv8,
            },
            team_b: TeamTemplateSpec::CompRotation {
                comps: four_flex.clone(),
                tier: GearTierPreset::PotentialLv8,
            },
            policy_a: PolicySpec::UtilityGuildWar,
            policy_b: PolicySpec::UtilityGuildWar,
        },
        ScenarioSpec {
            id: "guild_war_potential_lv10".into(),
            name: "帮战巅峰 · Potential Lv10 (Grade S +50%) 满配极限战".into(),
            description: "顶级 10 级潜能 +50% 主属性极端数值压力验证，检验秒杀/回合数下限".into(),
            context: ScenarioContextSpec::GuildWar {
                war_epoch: 3,
                map_id: "M10".into(),
            },
            max_turns: 28,
            default_battles: 32,
            base_seed: 2026_0103,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::CompRotation {
                comps: four_flex.clone(),
                tier: GearTierPreset::PotentialLv10,
            },
            team_b: TeamTemplateSpec::CompRotation {
                comps: four_flex.clone(),
                tier: GearTierPreset::PotentialLv10,
            },
            policy_a: PolicySpec::UtilityGuildWar,
            policy_b: PolicySpec::UtilityGuildWar,
        },
        ScenarioSpec {
            id: "cross_tier_safe6_vs_pot8".into(),
            name: "跨档位压制 · Safe Lv6 vs Potential Lv8".into(),
            description: "量化 8 级潜能相对 6 级安全套的真实胜率压制幅度，评估潜能销毁回报健康度".into(),
            context: ScenarioContextSpec::GuildWar {
                war_epoch: 2,
                map_id: "M09".into(),
            },
            max_turns: 28,
            default_battles: 32,
            base_seed: 2026_0104,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::CompRotation {
                comps: four_flex.clone(),
                tier: GearTierPreset::SafeLv6,
            },
            team_b: TeamTemplateSpec::CompRotation {
                comps: four_flex.clone(),
                tier: GearTierPreset::PotentialLv8,
            },
            policy_a: PolicySpec::UtilityGuildWar,
            policy_b: PolicySpec::UtilityGuildWar,
        },
        ScenarioSpec {
            id: "cross_tier_b_vs_safe6".into(),
            name: "成长梯度 · Standard B (Lv5) vs Safe Lv6 (Grade A)".into(),
            description: "验证中档丙品 5 级宝石过渡装 vs 成型乙品 6 级安全套的合理梯度差距".into(),
            context: ScenarioContextSpec::PvpWild {
                map_id: "M07".into(),
            },
            max_turns: 28,
            default_battles: 32,
            base_seed: 2026_0105,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexTianjian,
                tier: GearTierPreset::StandardB,
            },
            team_b: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexTianjian,
                tier: GearTierPreset::SafeLv6,
            },
            policy_a: PolicySpec::UtilityBalanced,
            policy_b: PolicySpec::UtilityBalanced,
        },
        ScenarioSpec {
            id: "dual_seal_rage_control".into(),
            name: "阵容克制 · 双封控怒阵 vs 双物暴力点杀阵".into(),
            description: "禁器+断药双灵虚配速控场 vs 双天剑阁点杀面伤混合爆发".into(),
            context: ScenarioContextSpec::GuildWar {
                war_epoch: 1,
                map_id: "M08".into(),
            },
            max_turns: 30,
            default_battles: 32,
            base_seed: 2026_0106,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexLingxu,
                tier: GearTierPreset::SafeLv6,
            },
            team_b: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::DoubleBurstPush,
                tier: GearTierPreset::SafeLv6,
            },
            policy_a: PolicySpec::UtilityFocus {
                profile: CombatProfile::GuildWarAllIn,
                focus_role: Some(ClassId::Jishi),
                aggressiveness: 1.15,
            },
            policy_b: PolicySpec::UtilityFocus {
                profile: CombatProfile::GuildWarAllIn,
                focus_role: Some(ClassId::Lingxu),
                aggressiveness: 1.35,
            },
        },
        ScenarioSpec {
            id: "dual_healer_attrition".into(),
            name: "消耗博弈 · 双医铁壁药抗阵 vs 双法面伤炸蓝阵".into(),
            description: "双济世谷（磐岳御兵盾+青莲业浪）持久战 vs 双玄雷殿雷霆震魂炸蓝面伤".into(),
            context: ScenarioContextSpec::GuildWar {
                war_epoch: 1,
                map_id: "M07".into(),
            },
            max_turns: 35,
            default_battles: 32,
            base_seed: 2026_0107,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::DoubleControlSustain,
                tier: GearTierPreset::SafeLv6,
            },
            team_b: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexXuanlei,
                tier: GearTierPreset::SafeLv6,
            },
            policy_a: PolicySpec::UtilityBalanced,
            policy_b: PolicySpec::UtilityGuildWar,
        },
        ScenarioSpec {
            id: "turtle_revive_vs_fox_camp".into(),
            name: "灵兽博弈 · 龟速玄甲灵龟拉人 vs 九尾仙狐感知守尸".into(),
            description: "全队首发玄甲灵龟（嘲讽/护盾/神佑/龟速拉人）对抗全队首发九尾仙狐（感知/群法守尸）".into(),
            context: ScenarioContextSpec::GuildWar {
                war_epoch: 1,
                map_id: "M09".into(),
            },
            max_turns: 32,
            default_battles: 32,
            base_seed: 2026_0108,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::Custom {
                heroes: turtle_team,
            },
            team_b: TeamTemplateSpec::Custom {
                heroes: fox_camp_team,
            },
            policy_a: PolicySpec::UtilityGuildWar,
            policy_b: PolicySpec::UtilityGuildWar,
        },
        ScenarioSpec {
            id: "pvp_wild_conserve".into(),
            name: "野外资源阀 · 保守省充能策略 vs 激进全倾泻策略".into(),
            description: "野外 PVP 每次释放法器扣 1 充能条件下，比较 Conservative 与 GuildWarAllIn 收益".into(),
            context: ScenarioContextSpec::PvpWild {
                map_id: "M06".into(),
            },
            max_turns: 28,
            default_battles: 32,
            base_seed: 2026_0109,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexTianjian,
                tier: GearTierPreset::SafeLv6,
            },
            team_b: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexTianjian,
                tier: GearTierPreset::SafeLv6,
            },
            policy_a: PolicySpec::UtilityConservative,
            policy_b: PolicySpec::UtilityGuildWar,
        },
        ScenarioSpec {
            id: "hexagram_sovereign_challenge".into(),
            name: "高智 NPC · 六十四卦满法器主宰 AI vs Safe Lv6 玩家队".into(),
            description: "验证 HexagramSovereign 公平事件追踪智能 NPC 对抗标准玩家均衡阵的压迫力".into(),
            context: ScenarioContextSpec::PveActivity {
                activity_id: "hexagram_trials".into(),
                stage: 1,
            },
            max_turns: 30,
            default_battles: 24,
            base_seed: 2026_0110,
            mirror_swap: false,
            verify_replays: 2,
            team_a: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexJishi,
                tier: GearTierPreset::SafeLv6,
            },
            team_b: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexLingxu,
                tier: GearTierPreset::SafeLv6,
            },
            policy_a: PolicySpec::UtilityGuildWar,
            policy_b: PolicySpec::HexagramSovereign,
        },
        ScenarioSpec {
            id: "star_mansion_elite_trial".into(),
            name: "高智 NPC · 二十八宿青龙控场阵 vs 均衡玩家队".into(),
            description: "二十八宿 Elite AI（青龙·角木双封阵策略）对抗标准玩家 Safe Lv6 队".into(),
            context: ScenarioContextSpec::PveActivity {
                activity_id: "star_mansions".into(),
                stage: 1,
            },
            max_turns: 28,
            default_battles: 24,
            base_seed: 2026_0111,
            mirror_swap: false,
            verify_replays: 2,
            team_a: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexTianjian,
                tier: GearTierPreset::SafeLv6,
            },
            team_b: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexLingxu,
                tier: GearTierPreset::SafeLv6,
            },
            policy_a: PolicySpec::UtilityBalanced,
            policy_b: PolicySpec::StarMansion {
                formation: StarMansionFormation::AzureDragonControl,
            },
        },
        ScenarioSpec {
            id: "ai_vs_random_sanity".into(),
            name: "策略标定 · UtilityGuildWar vs RandomLegal 随机基线".into(),
            description: "策略强度下限标定：验证工程化 Utility AI 在 10v10 中对随机合法动作的压倒性胜率".into(),
            context: ScenarioContextSpec::GuildWar {
                war_epoch: 1,
                map_id: "M06".into(),
            },
            max_turns: 25,
            default_battles: 20,
            base_seed: 2026_0112,
            mirror_swap: true,
            verify_replays: 2,
            team_a: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexTianjian,
                tier: GearTierPreset::SafeLv6,
            },
            team_b: TeamTemplateSpec::Preset {
                comp: TeamCompPreset::FlexTianjian,
                tier: GearTierPreset::SafeLv6,
            },
            policy_a: PolicySpec::UtilityGuildWar,
            policy_b: PolicySpec::RandomLegal,
        },
    ]
}
