//! Evolutionary loadout/composition explorer & game-theoretic Meta solver (Bradley-Terry Elo,
//! Zero-Sum Nash Equilibrium via MWU/Replicator Dynamics, AlphaRank & Component Auditor).
//!
//! Actively discovers hidden overpowered builds and zero-usage/underperforming design elements
//! across compositions, 4 enlightenment schools, 6 gems, 10 sub-affixes, 18 talents, 24 artifacts,
//! and 5 summon pet archetypes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use game_core::{BattleEngine, BattleInitState, DeterministicRng};
use game_data::{ClassId, EnlightenmentSchool, EquipSlot, GameData, GemKind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use shared_proto::{BattleEvent, BattleSide};
use thiserror::Error;

use crate::arena::{ArenaError, ArenaMatchConfig};
use crate::balance::ab_test::tiebreak_hp;
use crate::loadout::{
    build_hero_loadout, default_ten_slot_artifacts, AffixFocus, EnlightenmentPlan, GearTierPreset,
    HeroLoadoutSpec, PetRosterSpec, TalentRoutePreset, TeamCompPreset,
};
use crate::opponents::{ArenaController, PolicySpec};

#[derive(Debug, Error)]
pub enum MetaError {
    #[error("arena error: {0}")]
    Arena(#[from] ArenaError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid meta solver config: {0}")]
    InvalidConfig(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnlightenmentMetaStyle {
    RoleDefault,
    AllJifeng6,
    AllYanyang6,
    AllYouming6,
    AllQinglian6,
    Hybrid4And2Speed,
}

impl EnlightenmentMetaStyle {
    pub const ALL: [Self; 6] = [
        Self::RoleDefault,
        Self::AllJifeng6,
        Self::AllYanyang6,
        Self::AllYouming6,
        Self::AllQinglian6,
        Self::Hybrid4And2Speed,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::RoleDefault => "默认点化",
            Self::AllJifeng6 => "全员6疾风",
            Self::AllYanyang6 => "全员6炎阳",
            Self::AllYouming6 => "全员6幽冥",
            Self::AllQinglian6 => "全员6青莲",
            Self::Hybrid4And2Speed => "4+2疾风混搭",
        }
    }

    fn plan_for_class(self, cid: ClassId) -> EnlightenmentPlan {
        match self {
            Self::RoleDefault => EnlightenmentPlan::default_for_class(cid),
            Self::AllJifeng6 => EnlightenmentPlan::FullSet6(EnlightenmentSchool::Jifeng),
            Self::AllYanyang6 => EnlightenmentPlan::FullSet6(EnlightenmentSchool::Yanyang),
            Self::AllYouming6 => EnlightenmentPlan::FullSet6(EnlightenmentSchool::Youming),
            Self::AllQinglian6 => EnlightenmentPlan::FullSet6(EnlightenmentSchool::Qinglian),
            Self::Hybrid4And2Speed => {
                let major = match cid {
                    ClassId::Tianjian => EnlightenmentSchool::Yanyang,
                    ClassId::Xuanlei => EnlightenmentSchool::Youming,
                    ClassId::Jishi => EnlightenmentSchool::Qinglian,
                    ClassId::Lingxu => EnlightenmentSchool::Jifeng,
                };
                if major == EnlightenmentSchool::Jifeng {
                    EnlightenmentPlan::FullSet6(EnlightenmentSchool::Jifeng)
                } else {
                    EnlightenmentPlan::Split4And2 {
                        major,
                        minor: EnlightenmentSchool::Jifeng,
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GemMetaStyle {
    RoleDefault,
    FullSpeedRush,
    MaxOffense,
    TankSustain,
}

impl GemMetaStyle {
    pub const ALL: [Self; 4] = [
        Self::RoleDefault,
        Self::FullSpeedRush,
        Self::MaxOffense,
        Self::TankSustain,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::RoleDefault => "常规宝石",
            Self::FullSpeedRush => "全敏抢速宝石",
            Self::MaxOffense => "极限输出宝石",
            Self::TankSustain => "血耐龟甲宝石",
        }
    }

    fn overrides_for_class(self, cid: ClassId) -> BTreeMap<EquipSlot, GemKind> {
        let mut map = BTreeMap::new();
        match self {
            Self::RoleDefault => {}
            Self::FullSpeedRush => {
                // Belt & Boots both allow Liufeng (+15 SPD/lv)
                map.insert(EquipSlot::Belt, GemKind::Liufeng);
                map.insert(EquipSlot::Boots, GemKind::Liufeng);
            }
            Self::MaxOffense => {
                if cid == ClassId::Tianjian {
                    map.insert(EquipSlot::Weapon, GemKind::Chiyang);
                    map.insert(EquipSlot::Helmet, GemKind::Chiyang);
                } else {
                    map.insert(EquipSlot::Weapon, GemKind::Xuanling);
                    map.insert(EquipSlot::Necklace, GemKind::Xuanling);
                }
            }
            Self::TankSustain => {
                map.insert(EquipSlot::Helmet, GemKind::Xuantie);
                map.insert(EquipSlot::Armor, GemKind::Changsheng);
                map.insert(EquipSlot::Belt, GemKind::Changsheng);
                map.insert(EquipSlot::Boots, GemKind::Biyu);
            }
        }
        map
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AffixMetaStyle {
    RoleDefault,
    SpeedControlAll,
    OffenseCritAll,
    TankSustainAll,
}

impl AffixMetaStyle {
    pub const ALL: [Self; 4] = [
        Self::RoleDefault,
        Self::SpeedControlAll,
        Self::OffenseCritAll,
        Self::TankSustainAll,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::RoleDefault => "常规词条",
            Self::SpeedControlAll => "全敏控词条",
            Self::OffenseCritAll => "极限暴攻词条",
            Self::TankSustainAll => "血耐抗封词条",
        }
    }

    fn focus_for_class(self, cid: ClassId) -> AffixFocus {
        match self {
            Self::RoleDefault => match cid {
                ClassId::Lingxu => AffixFocus::SpeedControl,
                ClassId::Tianjian => AffixFocus::PhysicalBurst,
                ClassId::Xuanlei => AffixFocus::MagicBurst,
                ClassId::Jishi => AffixFocus::TankSustain,
            },
            Self::SpeedControlAll => AffixFocus::SpeedControl,
            Self::OffenseCritAll => match cid {
                ClassId::Tianjian => AffixFocus::PhysicalBurst,
                _ => AffixFocus::MagicBurst,
            },
            Self::TankSustainAll => AffixFocus::TankSustain,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetOpeningStyle {
    RoleDefault,
    AllChiRush,
    AllFoxPerception,
    AllYunlingSpeed,
    IronTurtleGolem,
}

impl PetOpeningStyle {
    pub const ALL: [Self; 5] = [
        Self::RoleDefault,
        Self::AllChiRush,
        Self::AllFoxPerception,
        Self::AllYunlingSpeed,
        Self::IronTurtleGolem,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::RoleDefault => "常规混编宠",
            Self::AllChiRush => "5苍渊螭强推",
            Self::AllFoxPerception => "5九尾狐反隐群法",
            Self::AllYunlingSpeed => "5云灵团隐身配速",
            Self::IronTurtleGolem => "龟傀铁桶防反",
        }
    }

    fn roster_for_class(self, cid: ClassId, slot: usize, tier: GearTierPreset) -> PetRosterSpec {
        let grade = tier.pet_grade();
        let ids: Vec<&str> = match self {
            Self::RoleDefault => return PetRosterSpec::default_for_class(cid, grade),
            Self::AllChiRush => vec![
                "pet_cangyuan_chi",
                "pet_jiuwei_fox",
                "pet_yunling",
                "pet_moyu_golem",
                "pet_xuanjia_turtle",
            ],
            Self::AllFoxPerception => vec![
                "pet_jiuwei_fox",
                "pet_cangyuan_chi",
                "pet_yunling",
                "pet_xuanjia_turtle",
                "pet_moyu_golem",
            ],
            Self::AllYunlingSpeed => vec![
                "pet_yunling",
                "pet_cangyuan_chi",
                "pet_jiuwei_fox",
                "pet_moyu_golem",
                "pet_xuanjia_turtle",
            ],
            Self::IronTurtleGolem => {
                if slot.is_multiple_of(2) {
                    vec![
                        "pet_xuanjia_turtle",
                        "pet_moyu_golem",
                        "pet_yunling",
                        "pet_jiuwei_fox",
                        "pet_cangyuan_chi",
                    ]
                } else {
                    vec![
                        "pet_moyu_golem",
                        "pet_xuanjia_turtle",
                        "pet_yunling",
                        "pet_cangyuan_chi",
                        "pet_jiuwei_fox",
                    ]
                }
            }
        };
        PetRosterSpec {
            archetype_ids: ids.into_iter().map(String::from).collect(),
            pet_grade: grade,
            speed_tune_support: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TalentMetaStyle {
    Standard,
    AggressiveFork,
    ControlGuardFork,
}

impl TalentMetaStyle {
    pub const ALL: [Self; 3] = [Self::Standard, Self::AggressiveFork, Self::ControlGuardFork];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Standard => "标准天赋",
            Self::AggressiveFork => "激进输出分支",
            Self::ControlGuardFork => "控防反制分支",
        }
    }

    fn route_for_class(self, cid: ClassId) -> TalentRoutePreset {
        match self {
            Self::Standard => TalentRoutePreset::default_for_class(cid),
            Self::AggressiveFork => match cid {
                ClassId::Lingxu => TalentRoutePreset::LxSpeedThunder,
                ClassId::Tianjian => TalentRoutePreset::TjAoeShred,
                ClassId::Xuanlei => TalentRoutePreset::XlSingleBurstCombo,
                ClassId::Jishi => TalentRoutePreset::JsLotusWrathHybrid,
            },
            Self::ControlGuardFork => match cid {
                ClassId::Lingxu => TalentRoutePreset::LxSealMedicineSpeed,
                ClassId::Tianjian => TalentRoutePreset::TjCounterGuard,
                ClassId::Xuanlei => TalentRoutePreset::XlWardControl,
                ClassId::Jishi => TalentRoutePreset::JsSingleHealPhysWard,
            },
        }
    }
}

/// Combinatorial team-build genome searched by the evolutionary explorer.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BuildGenome {
    pub comp: TeamCompPreset,
    pub enlightenment: EnlightenmentMetaStyle,
    pub gems: GemMetaStyle,
    pub affixes: AffixMetaStyle,
    pub pet_opening: PetOpeningStyle,
    pub talents: TalentMetaStyle,
}

impl BuildGenome {
    pub fn id(&self) -> String {
        format!(
            "{:?}_{:?}_{:?}_{:?}_{:?}_{:?}",
            self.comp, self.enlightenment, self.gems, self.affixes, self.pet_opening, self.talents
        )
        .to_ascii_lowercase()
    }

    pub fn display_name(&self) -> String {
        format!(
            "{:?} | {} · {} · {} · {} · {}",
            self.comp,
            self.enlightenment.label(),
            self.gems.label(),
            self.affixes.label(),
            self.pet_opening.label(),
            self.talents.label(),
        )
    }

    pub fn materialize(&self, tier: GearTierPreset) -> Vec<HeroLoadoutSpec> {
        self.comp
            .classes()
            .into_iter()
            .enumerate()
            .map(|(slot, cid)| HeroLoadoutSpec {
                class_id: cid,
                name: None,
                gear_tier: tier,
                affix_focus: self.affixes.focus_for_class(cid),
                gem_overrides: self.gems.overrides_for_class(cid),
                enlightenment: self.enlightenment.plan_for_class(cid),
                talent_route: self.talents.route_for_class(cid),
                artifact_ids: default_ten_slot_artifacts(cid)
                    .into_iter()
                    .map(String::from)
                    .collect(),
                artifact_charges: 15,
                initial_rage: 80,
                pet_roster: self.pet_opening.roster_for_class(cid, slot, tier),
            })
            .collect()
    }

    fn mutate(&self, rng: &mut DeterministicRng) -> Self {
        let mut next = self.clone();
        let all_comps = [
            TeamCompPreset::FlexLingxu,
            TeamCompPreset::FlexTianjian,
            TeamCompPreset::FlexXuanlei,
            TeamCompPreset::FlexJishi,
            TeamCompPreset::DoubleBurstPush,
            TeamCompPreset::DoubleControlSustain,
        ];
        // Mutate 1 or 2 independent gene loci
        let flips = 1 + rng.gen_index(2);
        for _ in 0..flips {
            match rng.gen_index(6) {
                0 => next.comp = all_comps[rng.gen_index(all_comps.len())],
                1 => {
                    next.enlightenment = EnlightenmentMetaStyle::ALL
                        [rng.gen_index(EnlightenmentMetaStyle::ALL.len())]
                }
                2 => next.gems = GemMetaStyle::ALL[rng.gen_index(GemMetaStyle::ALL.len())],
                3 => next.affixes = AffixMetaStyle::ALL[rng.gen_index(AffixMetaStyle::ALL.len())],
                4 => {
                    next.pet_opening =
                        PetOpeningStyle::ALL[rng.gen_index(PetOpeningStyle::ALL.len())]
                }
                _ => next.talents = TalentMetaStyle::ALL[rng.gen_index(TalentMetaStyle::ALL.len())],
            }
        }
        next
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaSolverConfig {
    pub tier: GearTierPreset,
    pub max_turns: u16,
    /// Number of evolutionary mutation generations to explore beyond the curated seed pool.
    pub generations: usize,
    /// Candidate offspring generated per generation.
    pub offspring_per_gen: usize,
    /// Mirror-swapped battles per anchor matchup during evolutionary fitness screening.
    pub evo_battles_per_anchor: usize,
    /// Number of elite archetypes promoted to the full KxK round-robin game-theoretic matrix.
    pub top_k: usize,
    /// Mirror-swapped CRN battles per unordered pair (i < j) in the round-robin matrix.
    pub rr_battles_per_pair: usize,
    /// AlphaRank selection intensity parameter.
    pub alpharank_alpha: f64,
    pub seed: u64,
}

impl Default for MetaSolverConfig {
    fn default() -> Self {
        Self {
            tier: GearTierPreset::SafeLv6,
            max_turns: 28,
            generations: 3,
            offspring_per_gen: 8,
            evo_battles_per_anchor: 16,
            top_k: 8,
            rr_battles_per_pair: 32,
            alpharank_alpha: 20.0,
            seed: 2026_7007,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaBuildEntry {
    pub rank: usize,
    pub id: String,
    pub name: String,
    pub origin: String,
    pub genome: BuildGenome,
    pub avg_winrate_pct: f64,
    pub min_matchup_winrate_pct: f64,
    pub max_matchup_winrate_pct: f64,
    pub elo: f64,
    pub nash_share_pct: f64,
    pub alpharank_share_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentAuditEntry {
    pub category: String,
    pub id: String,
    pub name: String,
    pub pick_rate_pct: f64,
    pub nash_weighted_share_pct: f64,
    pub casts_per_battle: Option<f64>,
    pub winrate_when_present_pct: f64,
    pub winrate_lift_pct: f64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaAlert {
    pub severity: String,
    pub kind: String,
    pub target: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaAnalysisReport {
    pub tier: GearTierPreset,
    pub tier_label: String,
    pub candidates_evaluated: usize,
    pub round_robin_battles: usize,
    pub seed: u64,
    pub builds: Vec<MetaBuildEntry>,
    /// Antisymmetric K x K winrate matrix in percentage `[0..100]`.
    pub payoff_matrix_pct: Vec<Vec<f64>>,
    pub nash_exploitability: f64,
    pub shannon_entropy: f64,
    pub normalized_diversity: f64,
    pub effective_archetypes: f64,
    pub rps_cycles_detected: Vec<String>,
    pub meta_health_verdict: String,
    pub alerts: Vec<MetaAlert>,
    pub artifact_audit: Vec<ComponentAuditEntry>,
    pub enlightenment_audit: Vec<ComponentAuditEntry>,
    pub talent_audit: Vec<ComponentAuditEntry>,
    pub pet_audit: Vec<ComponentAuditEntry>,
    pub affix_audit: Vec<ComponentAuditEntry>,
}

impl MetaAnalysisReport {
    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# XianArena 演化配装寻优与博弈 Meta 分析报告 (`{}`)\n\n",
            self.tier_label
        ));
        md.push_str(&format!(
            "- **演化探索候选数**: `{}` | **循环赛总场次**: `{}` | **Base Seed**: `{}`\n",
            self.candidates_evaluated, self.round_robin_battles, self.seed
        ));
        md.push_str(&format!(
            "- **Meta 多样性**: Shannon Entropy = `{:.3}` (`{:.1}%` 归一化) | **有效流派数 N_eff** = `{:.2}` | **Nash 可剥削度** = `{:.4}`\n",
            self.shannon_entropy,
            self.normalized_diversity * 100.0,
            self.effective_archetypes,
            self.nash_exploitability
        ));
        md.push_str(&format!("- **环境健康判定**: **{}**\n", self.meta_health_verdict));
        if !self.rps_cycles_detected.is_empty() {
            md.push_str(&format!(
                "- **克制闭环 (RPS Cycles)**: {} 组（示例：`{}`）\n",
                self.rps_cycles_detected.len(),
                self.rps_cycles_detected[0]
            ));
        }
        md.push('\n');

        if !self.alerts.is_empty() {
            md.push_str("## 1. 超模套路 / 下水道废品预警清单\n\n");
            md.push_str("| 级别 | 类型 | 目标 | 诊断详情 |\n");
            md.push_str("| :---: | :--- | :--- | :--- |\n");
            for a in &self.alerts {
                md.push_str(&format!(
                    "| {} | `{}` | `{}` | {} |\n",
                    a.severity, a.kind, a.target, a.detail
                ));
            }
            md.push('\n');
        }

        md.push_str("## 2. Top-K 演化配装榜单（Elo / Nash / AlphaRank）\n\n");
        md.push_str("| 排名 | 来源 | 配装方案 | 均胜率 | 最差对局 | Elo | Nash 占比 | AlphaRank 占比 |\n");
        md.push_str("| :---: | :---: | :--- | :---: | :---: | :---: | :---: | :---: |\n");
        for b in &self.builds {
            md.push_str(&format!(
                "| {} | `{}` | {} | {:.2}% | {:.2}% | **{:.0}** | {:.2}% | {:.2}% |\n",
                b.rank,
                b.origin,
                b.name,
                b.avg_winrate_pct,
                b.min_matchup_winrate_pct,
                b.elo,
                b.nash_share_pct,
                b.alpharank_share_pct,
            ));
        }
        md.push('\n');

        md.push_str("## 3. 交叉对阵胜率矩阵 `M[i, j]` (%)\n\n");
        let mut header = "| # |".to_string();
        let mut sep = "| :---: |".to_string();
        for b in &self.builds {
            header.push_str(&format!(" #{} |", b.rank));
            sep.push_str(" :---: |");
        }
        md.push_str(&header);
        md.push('\n');
        md.push_str(&sep);
        md.push('\n');
        for (i, row) in self.payoff_matrix_pct.iter().enumerate() {
            let mut line = format!("| **#{}** |", i + 1);
            for &v in row {
                line.push_str(&format!(" {:.1}% |", v));
            }
            line.push('\n');
            md.push_str(&line);
        }
        md.push('\n');

        md.push_str("## 4. 部件级选取率、释放率与胜负贡献审计\n\n");
        append_audit_table(&mut md, "4.1 四大点化流派审计", &self.enlightenment_audit, false);
        append_audit_table(&mut md, "4.2 五大召唤兽原型审计", &self.pet_audit, true);
        append_audit_table(&mut md, "4.3 24 件战术法器释放与贡献审计", &self.artifact_audit, true);
        append_audit_table(&mut md, "4.4 18 项职业天赋审计", &self.talent_audit, false);
        append_audit_table(&mut md, "4.5 10 类装备副词条胜率贡献审计", &self.affix_audit, false);

        md
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(), MetaError> {
        fs::create_dir_all(out_dir)?;
        let stem = format!("meta_{:?}", self.tier).to_ascii_lowercase();
        let json_path = out_dir.join(format!("{stem}_report.json"));
        let md_path = out_dir.join(format!("{stem}_report.md"));
        fs::write(
            json_path,
            serde_json::to_string_pretty(self).expect("serialize meta report"),
        )?;
        fs::write(md_path, self.render_markdown())?;
        Ok(())
    }
}

fn append_audit_table(
    md: &mut String,
    title: &str,
    entries: &[ComponentAuditEntry],
    show_casts: bool,
) {
    md.push_str(&format!("### {title}\n\n"));
    if show_casts {
        md.push_str("| ID | 名称 | 选取率 | Nash加权占比 | 场均释放 | 出场胜率 | Δ胜率贡献 | 状态 |\n");
        md.push_str("| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n");
        for e in entries {
            let casts = e
                .casts_per_battle
                .map(|c| format!("{:.2}", c))
                .unwrap_or_else(|| "—".into());
            md.push_str(&format!(
                "| `{}` | {} | {:.1}% | {:.1}% | {} | {:.1}% | {:+.2}% | {} |\n",
                e.id,
                e.name,
                e.pick_rate_pct,
                e.nash_weighted_share_pct,
                casts,
                e.winrate_when_present_pct,
                e.winrate_lift_pct,
                e.status
            ));
        }
    } else {
        md.push_str("| ID | 名称 | 选取率 | Nash加权占比 | 出场胜率 | Δ胜率贡献 | 状态 |\n");
        md.push_str("| :--- | :--- | :---: | :---: | :---: | :---: | :---: |\n");
        for e in entries {
            md.push_str(&format!(
                "| `{}` | {} | {:.1}% | {:.1}% | {:.1}% | {:+.2}% | {} |\n",
                e.id,
                e.name,
                e.pick_rate_pct,
                e.nash_weighted_share_pct,
                e.winrate_when_present_pct,
                e.winrate_lift_pct,
                e.status
            ));
        }
    }
    md.push('\n');
}

/// Run evolutionary build exploration + full KxK round-robin game-theoretic Meta solver + component audit.
pub fn run_meta_analysis(
    data: &GameData,
    cfg: &MetaSolverConfig,
) -> Result<MetaAnalysisReport, MetaError> {
    if cfg.top_k < 2 {
        return Err(MetaError::InvalidConfig("top_k must be >= 2".into()));
    }

    let mut rng = DeterministicRng::new(cfg.seed);

    // 1. Seed diverse initial pool covering all comps, enlightenments, gems, affixes, pets & talents
    let mut pool: Vec<(BuildGenome, String)> = curated_seed_genomes()
        .into_iter()
        .map(|g| (g, "seed".to_string()))
        .collect();
    let mut seen: BTreeSet<String> = pool.iter().map(|(g, _)| g.id()).collect();

    // Anchor benchmarks for fast evolutionary screening
    let mut anchors: Vec<BuildGenome> = vec![
        pool[0].0.clone(),
        pool[1].0.clone(),
        pool[2].0.clone(),
        pool[4].0.clone(),
    ];

    let evo_battles = cfg.evo_battles_per_anchor.max(2);
    let evo_even = evo_battles - (evo_battles % 2);

    // Evaluate initial seed fitness vs anchors
    let mut scored: Vec<(BuildGenome, String, f64)> = Vec::with_capacity(pool.len());
    for (idx, (g, origin)) in pool.drain(..).enumerate() {
        let fit = eval_genome_vs_anchors(
            data,
            &g,
            &anchors,
            cfg.tier,
            cfg.max_turns,
            evo_even,
            cfg.seed ^ (idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15),
        )?;
        scored.push((g, origin, fit));
    }
    sort_scored(&mut scored);

    // 2. Evolutionary generations: mutate top elites, screen against adaptive anchors
    for gen in 1..=cfg.generations {
        // Refresh anchors with current #1, #2, and #3 elites so evolution adapts to emerging Meta!
        anchors = scored
            .iter()
            .take(4.min(scored.len()))
            .map(|(g, _, _)| g.clone())
            .collect();

        let parent_count = 5.min(scored.len());
        let mut offspring = Vec::new();
        let mut attempts = 0;
        while offspring.len() < cfg.offspring_per_gen && attempts < cfg.offspring_per_gen * 8 {
            attempts += 1;
            let parent = &scored[rng.gen_index(parent_count)].0;
            let child = parent.mutate(&mut rng);
            let cid = child.id();
            if seen.insert(cid) {
                offspring.push(child);
            }
        }

        for (o_idx, child) in offspring.into_iter().enumerate() {
            let fit = eval_genome_vs_anchors(
                data,
                &child,
                &anchors,
                cfg.tier,
                cfg.max_turns,
                evo_even,
                cfg.seed ^ ((gen as u64) << 20) ^ (o_idx as u64 + 17),
            )?;
            scored.push((child, format!("evo_g{gen}"), fit));
        }
        sort_scored(&mut scored);
    }

    let candidates_evaluated = scored.len();

    // 3. Select Top-K distinct builds for exact round-robin matrix
    let k = cfg.top_k.min(scored.len());
    let elites: Vec<(BuildGenome, String)> = scored
        .into_iter()
        .take(k)
        .map(|(g, o, _)| (g, o))
        .collect();
    let elite_specs: Vec<Vec<HeroLoadoutSpec>> = elites
        .iter()
        .map(|(g, _)| g.materialize(cfg.tier))
        .collect();

    // 4. Full round-robin mirror-swapped CRN tournament for all pairs i < j
    let rr_even = {
        let b = cfg.rr_battles_per_pair.max(2);
        b - (b % 2)
    };
    let mut pair_tasks: Vec<(usize, usize)> = Vec::new();
    for i in 0..k {
        for j in (i + 1)..k {
            pair_tasks.push((i, j));
        }
    }

    let pair_results: Result<Vec<PairMatchupOutcome>, ArenaError> = pair_tasks
        .par_iter()
        .enumerate()
        .map(|(p_idx, &(i, j))| {
            run_pair_round_robin(
                data,
                i,
                j,
                &elite_specs[i],
                &elite_specs[j],
                cfg.max_turns,
                rr_even,
                cfg.seed ^ 0xBB00_0000 ^ (p_idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9),
            )
        })
        .collect();
    let pair_results = pair_results?;

    let mut matrix = vec![vec![0.5f64; k]; k];
    let mut total_rr_battles = 0usize;
    let mut telemetry_acc = ComponentTelemetryCollector::default();
    for res in &pair_results {
        matrix[res.i][res.j] = res.winrate_i;
        matrix[res.j][res.i] = 1.0 - res.winrate_i;
        total_rr_battles += res.battles;
        telemetry_acc.merge(&res.comp_stats);
    }

    // 5. Game-theoretic solvers: Bradley-Terry Elo, Zero-Sum Nash MWU, AlphaRank
    let elos = solve_bradley_terry_elo(&matrix);
    let (nash_dist, exploitability) = solve_zero_sum_nash(&matrix, 4000);
    let alpharank_dist = solve_alpharank(&matrix, cfg.alpharank_alpha, 50);

    // 6. Build ranked MetaBuildEntry list (sorted by Elo / Nash)
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by(|&a, &b| {
        elos[b]
            .total_cmp(&elos[a])
            .then_with(|| nash_dist[b].total_cmp(&nash_dist[a]))
    });

    let mut builds = Vec::with_capacity(k);
    let mut reordered_matrix = vec![vec![50.0f64; k]; k];
    for (new_i, &old_i) in order.iter().enumerate() {
        for (new_j, &old_j) in order.iter().enumerate() {
            reordered_matrix[new_i][new_j] = round2(matrix[old_i][old_j] * 100.0);
        }
        let others: Vec<f64> = (0..k)
            .filter(|&j| j != old_i)
            .map(|j| matrix[old_i][j] * 100.0)
            .collect();
        let avg_wr = others.iter().sum::<f64>() / others.len().max(1) as f64;
        let min_wr = others.iter().copied().fold(100.0f64, f64::min);
        let max_wr = others.iter().copied().fold(0.0f64, f64::max);

        builds.push(MetaBuildEntry {
            rank: new_i + 1,
            id: elites[old_i].0.id(),
            name: elites[old_i].0.display_name(),
            origin: elites[old_i].1.clone(),
            genome: elites[old_i].0.clone(),
            avg_winrate_pct: round2(avg_wr),
            min_matchup_winrate_pct: round2(min_wr),
            max_matchup_winrate_pct: round2(max_wr),
            elo: round2(elos[old_i]),
            nash_share_pct: round2(nash_dist[old_i] * 100.0),
            alpharank_share_pct: round2(alpharank_dist[old_i] * 100.0),
        });
    }

    // 7. Diversity, RPS cycles & component-level audits
    let shannon = shannon_entropy(&nash_dist);
    let max_h = (k as f64).ln().max(1e-9);
    let norm_div = (shannon / max_h).clamp(0.0, 1.0);
    let n_eff = shannon.exp();
    let rps_cycles = detect_rps_cycles(&reordered_matrix, &builds);

    let (artifact_audit, enlightenment_audit, talent_audit, pet_audit, affix_audit) =
        build_component_audits(data, &builds, &telemetry_acc, total_rr_battles);

    let (meta_health_verdict, alerts) = diagnose_meta_health(
        &builds,
        n_eff,
        &artifact_audit,
        &enlightenment_audit,
        &pet_audit,
    );

    Ok(MetaAnalysisReport {
        tier: cfg.tier,
        tier_label: cfg.tier.label().to_string(),
        candidates_evaluated,
        round_robin_battles: total_rr_battles,
        seed: cfg.seed,
        builds,
        payoff_matrix_pct: reordered_matrix,
        nash_exploitability: round4(exploitability),
        shannon_entropy: round4(shannon),
        normalized_diversity: round4(norm_div),
        effective_archetypes: round2(n_eff),
        rps_cycles_detected: rps_cycles,
        meta_health_verdict,
        alerts,
        artifact_audit,
        enlightenment_audit,
        talent_audit,
        pet_audit,
        affix_audit,
    })
}

fn curated_seed_genomes() -> Vec<BuildGenome> {
    vec![
        // 1. Standard balanced guild-war baseline
        BuildGenome {
            comp: TeamCompPreset::FlexLingxu,
            enlightenment: EnlightenmentMetaStyle::RoleDefault,
            gems: GemMetaStyle::RoleDefault,
            affixes: AffixMetaStyle::RoleDefault,
            pet_opening: PetOpeningStyle::RoleDefault,
            talents: TalentMetaStyle::Standard,
        },
        // 2. All-Speed Jifeng + Liufeng rush
        BuildGenome {
            comp: TeamCompPreset::FlexLingxu,
            enlightenment: EnlightenmentMetaStyle::AllJifeng6,
            gems: GemMetaStyle::FullSpeedRush,
            affixes: AffixMetaStyle::SpeedControlAll,
            pet_opening: PetOpeningStyle::AllYunlingSpeed,
            talents: TalentMetaStyle::AggressiveFork,
        },
        // 3. Double Physical Burst + All Yanyang6 + 5 Chi Rush
        BuildGenome {
            comp: TeamCompPreset::DoubleBurstPush,
            enlightenment: EnlightenmentMetaStyle::AllYanyang6,
            gems: GemMetaStyle::MaxOffense,
            affixes: AffixMetaStyle::OffenseCritAll,
            pet_opening: PetOpeningStyle::AllChiRush,
            talents: TalentMetaStyle::AggressiveFork,
        },
        // 4. Magic Cleave + All Youming6 + 5 Fox Perception
        BuildGenome {
            comp: TeamCompPreset::FlexXuanlei,
            enlightenment: EnlightenmentMetaStyle::AllYouming6,
            gems: GemMetaStyle::MaxOffense,
            affixes: AffixMetaStyle::OffenseCritAll,
            pet_opening: PetOpeningStyle::AllFoxPerception,
            talents: TalentMetaStyle::AggressiveFork,
        },
        // 5. Double Control Sustain + All Qinglian6 + Iron Turtle/Golem
        BuildGenome {
            comp: TeamCompPreset::DoubleControlSustain,
            enlightenment: EnlightenmentMetaStyle::AllQinglian6,
            gems: GemMetaStyle::TankSustain,
            affixes: AffixMetaStyle::TankSustainAll,
            pet_opening: PetOpeningStyle::IronTurtleGolem,
            talents: TalentMetaStyle::ControlGuardFork,
        },
        // 6. Hybrid 4+2 Speed Tianjian flex
        BuildGenome {
            comp: TeamCompPreset::FlexTianjian,
            enlightenment: EnlightenmentMetaStyle::Hybrid4And2Speed,
            gems: GemMetaStyle::FullSpeedRush,
            affixes: AffixMetaStyle::RoleDefault,
            pet_opening: PetOpeningStyle::RoleDefault,
            talents: TalentMetaStyle::Standard,
        },
        // 7. Flex Jishi anti-burst guard
        BuildGenome {
            comp: TeamCompPreset::FlexJishi,
            enlightenment: EnlightenmentMetaStyle::Hybrid4And2Speed,
            gems: GemMetaStyle::TankSustain,
            affixes: AffixMetaStyle::TankSustainAll,
            pet_opening: PetOpeningStyle::IronTurtleGolem,
            talents: TalentMetaStyle::ControlGuardFork,
        },
        // 8. Balanced Yanyang + Speed gems (mixed offensive-speed check)
        BuildGenome {
            comp: TeamCompPreset::FlexTianjian,
            enlightenment: EnlightenmentMetaStyle::AllYanyang6,
            gems: GemMetaStyle::FullSpeedRush,
            affixes: AffixMetaStyle::OffenseCritAll,
            pet_opening: PetOpeningStyle::AllFoxPerception,
            talents: TalentMetaStyle::Standard,
        },
        // 9. Double Control + Speed rush + Yunling
        BuildGenome {
            comp: TeamCompPreset::DoubleControlSustain,
            enlightenment: EnlightenmentMetaStyle::AllJifeng6,
            gems: GemMetaStyle::FullSpeedRush,
            affixes: AffixMetaStyle::SpeedControlAll,
            pet_opening: PetOpeningStyle::AllYunlingSpeed,
            talents: TalentMetaStyle::ControlGuardFork,
        },
        // 10. Double Burst + Qinglian sustain
        BuildGenome {
            comp: TeamCompPreset::DoubleBurstPush,
            enlightenment: EnlightenmentMetaStyle::AllQinglian6,
            gems: GemMetaStyle::RoleDefault,
            affixes: AffixMetaStyle::RoleDefault,
            pet_opening: PetOpeningStyle::AllChiRush,
            talents: TalentMetaStyle::Standard,
        },
    ]
}

fn sort_scored(scored: &mut [(BuildGenome, String, f64)]) {
    scored.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| a.0.id().cmp(&b.0.id()))
    });
}

fn eval_genome_vs_anchors(
    data: &GameData,
    candidate: &BuildGenome,
    anchors: &[BuildGenome],
    tier: GearTierPreset,
    max_turns: u16,
    even_battles: usize,
    seed: u64,
) -> Result<f64, ArenaError> {
    let cand_specs = candidate.materialize(tier);
    let anchor_specs: Vec<Vec<HeroLoadoutSpec>> =
        anchors.iter().map(|a| a.materialize(tier)).collect();

    let scores: Result<Vec<f64>, ArenaError> = anchor_specs
        .par_iter()
        .enumerate()
        .map(|(a_idx, a_spec)| {
            let mut wins = 0.0f64;
            let pairs = even_battles / 2;
            for p in 0..pairs {
                let s = seed
                    ^ ((a_idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                    ^ ((p as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
                // Forward: Candidate as TeamA
                let w1 = run_fast_match_outcome(
                    data,
                    &cand_specs,
                    a_spec,
                    max_turns,
                    s,
                    (p * 2 + 1) as u64,
                )?;
                wins += match w1 {
                    Some(BattleSide::TeamA) => 1.0,
                    Some(BattleSide::TeamB) => 0.0,
                    None => 0.5,
                };
                // Mirror: Candidate as TeamB on identical seed
                let w2 = run_fast_match_outcome(
                    data,
                    a_spec,
                    &cand_specs,
                    max_turns,
                    s,
                    (p * 2 + 2) as u64,
                )?;
                wins += match w2 {
                    Some(BattleSide::TeamB) => 1.0,
                    Some(BattleSide::TeamA) => 0.0,
                    None => 0.5,
                };
            }
            Ok(wins / even_battles as f64)
        })
        .collect();
    let scores = scores?;
    Ok(scores.iter().sum::<f64>() / scores.len().max(1) as f64)
}

#[derive(Default, Clone)]
struct SideStatAccum {
    appearances: usize,
    wins: f64,
    casts: usize,
}

#[derive(Default, Clone)]
struct ComponentTelemetryCollector {
    artifacts: BTreeMap<String, SideStatAccum>,
    enlightenments: BTreeMap<String, SideStatAccum>,
    talents: BTreeMap<String, SideStatAccum>,
    pets: BTreeMap<String, SideStatAccum>,
    affixes: BTreeMap<String, SideStatAccum>,
}

impl ComponentTelemetryCollector {
    fn merge(&mut self, other: &Self) {
        merge_map(&mut self.artifacts, &other.artifacts);
        merge_map(&mut self.enlightenments, &other.enlightenments);
        merge_map(&mut self.talents, &other.talents);
        merge_map(&mut self.pets, &other.pets);
        merge_map(&mut self.affixes, &other.affixes);
    }
}

fn merge_map(dst: &mut BTreeMap<String, SideStatAccum>, src: &BTreeMap<String, SideStatAccum>) {
    for (k, v) in src {
        let e = dst.entry(k.clone()).or_default();
        e.appearances += v.appearances;
        e.wins += v.wins;
        e.casts += v.casts;
    }
}

struct PairMatchupOutcome {
    i: usize,
    j: usize,
    battles: usize,
    winrate_i: f64,
    comp_stats: ComponentTelemetryCollector,
}

#[allow(clippy::too_many_arguments)]
fn run_pair_round_robin(
    data: &GameData,
    i: usize,
    j: usize,
    specs_i: &[HeroLoadoutSpec],
    specs_j: &[HeroLoadoutSpec],
    max_turns: u16,
    even_battles: usize,
    seed: u64,
) -> Result<PairMatchupOutcome, ArenaError> {
    let pairs = even_battles / 2;
    let mut wins_i = 0.0f64;
    let mut collector = ComponentTelemetryCollector::default();

    for p in 0..pairs {
        let s = seed ^ ((p as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        // Match 1: i as TeamA, j as TeamB
        let w1 = run_audited_match(
            data,
            specs_i,
            specs_j,
            max_turns,
            s,
            (p * 2 + 1) as u64,
            &mut collector,
        )?;
        wins_i += match w1 {
            Some(BattleSide::TeamA) => 1.0,
            Some(BattleSide::TeamB) => 0.0,
            None => 0.5,
        };
        // Match 2: j as TeamA, i as TeamB (exact mirror seed)
        let w2 = run_audited_match(
            data,
            specs_j,
            specs_i,
            max_turns,
            s,
            (p * 2 + 2) as u64,
            &mut collector,
        )?;
        wins_i += match w2 {
            Some(BattleSide::TeamB) => 1.0,
            Some(BattleSide::TeamA) => 0.0,
            None => 0.5,
        };
    }

    Ok(PairMatchupOutcome {
        i,
        j,
        battles: even_battles,
        winrate_i: wins_i / even_battles as f64,
        comp_stats: collector,
    })
}

fn run_fast_match_outcome(
    data: &GameData,
    team_a: &[HeroLoadoutSpec],
    team_b: &[HeroLoadoutSpec],
    max_turns: u16,
    seed: u64,
    battle_id: u64,
) -> Result<Option<BattleSide>, ArenaError> {
    let mut dummy = ComponentTelemetryCollector::default();
    run_match_inner(
        data,
        team_a,
        team_b,
        max_turns,
        seed,
        battle_id,
        false,
        &mut dummy,
    )
}

fn run_audited_match(
    data: &GameData,
    team_a: &[HeroLoadoutSpec],
    team_b: &[HeroLoadoutSpec],
    max_turns: u16,
    seed: u64,
    battle_id: u64,
    collector: &mut ComponentTelemetryCollector,
) -> Result<Option<BattleSide>, ArenaError> {
    run_match_inner(
        data,
        team_a,
        team_b,
        max_turns,
        seed,
        battle_id,
        true,
        collector,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_match_inner(
    data: &GameData,
    team_a: &[HeroLoadoutSpec],
    team_b: &[HeroLoadoutSpec],
    max_turns: u16,
    seed: u64,
    battle_id: u64,
    collect_audit: bool,
    collector: &mut ComponentTelemetryCollector,
) -> Result<Option<BattleSide>, ArenaError> {
    let cfg = ArenaMatchConfig::guild_war(battle_id, seed, team_a.to_vec(), team_b.to_vec());
    let mut units = Vec::with_capacity(team_a.len() + team_b.len());

    // Side-level component presence tracking for counterfactual win attribution
    let mut side_artifacts: [BTreeSet<String>; 2] = [BTreeSet::new(), BTreeSet::new()];
    let mut side_schools: [BTreeSet<String>; 2] = [BTreeSet::new(), BTreeSet::new()];
    let mut side_talents: [BTreeSet<String>; 2] = [BTreeSet::new(), BTreeSet::new()];
    let mut side_pets: [BTreeSet<String>; 2] = [BTreeSet::new(), BTreeSet::new()];
    let mut side_affixes: [BTreeSet<String>; 2] = [BTreeSet::new(), BTreeSet::new()];

    for (side_idx, (side, specs, mult, off, bias)) in [
        (BattleSide::TeamA, team_a, 0x9E37_79B9_7F4A_7C15u64, 97u64, 1u64),
        (BattleSide::TeamB, team_b, 0xBF58_476D_1CE4_E5B9u64, 131u64, 501u64),
    ]
    .into_iter()
    .enumerate()
    {
        for (slot, spec) in specs.iter().enumerate() {
            let unit_seed = seed
                .wrapping_mul(mult)
                .wrapping_add(slot as u64 * off + bias);
            let built = build_hero_loadout(data, side, slot as u8, spec, unit_seed)?;
            if collect_audit {
                for aid in &built.equipped_artifact_ids {
                    side_artifacts[side_idx].insert(aid.clone());
                }
                for (sch, _) in &built.active_resonances {
                    side_schools[side_idx].insert(enlightenment_id(*sch).to_string());
                }
                for (tid, rank) in &built.talent_build.allocations {
                    if *rank > 0 {
                        side_talents[side_idx].insert(tid.clone());
                    }
                }
                if let Some(starter) = built.pets.first() {
                    side_pets[side_idx].insert(starter.archetype_id.clone());
                }
                for eq in &built.equipped {
                    for af in &eq.affixes {
                        side_affixes[side_idx].insert(af.affix_id.clone());
                    }
                }
            }
            units.push(built.unit_init);
        }
    }

    let mut init = BattleInitState::new(battle_id, cfg.context.clone(), seed, units);
    init.max_turns = max_turns.max(1);
    let mut engine = BattleEngine::new(init, data)?;
    let mut ctrl_a = ArenaController::new(
        PolicySpec::UtilityGuildWar,
        BattleSide::TeamA,
        seed ^ 0xA5A5_0001,
    );
    let mut ctrl_b = ArenaController::new(
        PolicySpec::UtilityGuildWar,
        BattleSide::TeamB,
        seed ^ 0x5A5A_0002,
    );

    let mut scratch = Vec::with_capacity(64);
    let mut winner = None;
    for _ in 0..cfg.max_turns.max(1) {
        if engine.is_finished() {
            break;
        }
        for (u, cmd) in ctrl_a.decide_turn(&engine, data) {
            let _ = engine.submit_command(u, cmd);
        }
        for (u, cmd) in ctrl_b.decide_turn(&engine, data) {
            let _ = engine.submit_command(u, cmd);
        }
        let summary = engine.resolve_turn_headless(data, &mut scratch)?;
        ctrl_a.observe_turn(summary.turn, &scratch);
        ctrl_b.observe_turn(summary.turn, &scratch);

        if collect_audit {
            for ev in &scratch {
                match ev {
                    BattleEvent::ArtifactCast { artifact_id, .. } => {
                        collector
                            .artifacts
                            .entry(artifact_id.clone())
                            .or_default()
                            .casts += 1;
                    }
                    BattleEvent::SkillCast { actor, .. } if actor.slot >= 5 => {
                        if let Some(u) = engine.unit(*actor) {
                            if let Some(aid) = &u.pet_archetype_id {
                                collector.pets.entry(aid.clone()).or_default().casts += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if summary.finished {
            winner = summary.winner;
            break;
        }
    }

    if winner.is_none() {
        winner = tiebreak_hp(&engine);
    }

    if collect_audit {
        let win_a = match winner {
            Some(BattleSide::TeamA) => 1.0,
            Some(BattleSide::TeamB) => 0.0,
            None => 0.5,
        };
        let win_b = 1.0 - win_a;
        for (side_idx, w) in [(0usize, win_a), (1usize, win_b)] {
            record_presence(&mut collector.artifacts, &side_artifacts[side_idx], w);
            record_presence(&mut collector.enlightenments, &side_schools[side_idx], w);
            record_presence(&mut collector.talents, &side_talents[side_idx], w);
            record_presence(&mut collector.pets, &side_pets[side_idx], w);
            record_presence(&mut collector.affixes, &side_affixes[side_idx], w);
        }
    }

    Ok(winner)
}

fn record_presence(
    map: &mut BTreeMap<String, SideStatAccum>,
    ids: &BTreeSet<String>,
    win_val: f64,
) {
    for id in ids {
        let e = map.entry(id.clone()).or_default();
        e.appearances += 1;
        e.wins += win_val;
    }
}

/// Maximum-likelihood Bradley-Terry Elo solver via Minorization-Maximization (MM).
/// Input `winrate[i][j]` in `[0.0, 1.0]` with `winrate[i][j] + winrate[j][i] = 1.0`.
pub fn solve_bradley_terry_elo(winrate: &[Vec<f64>]) -> Vec<f64> {
    let k = winrate.len();
    if k == 0 {
        return Vec::new();
    }
    if k == 1 {
        return vec![1500.0];
    }

    // Tiny Laplace smoothing prevents infinite Elo when a build wins 100.0% of all matchups
    let eps = 1e-3;
    let mut p = vec![1.0f64; k];
    for _ in 0..300 {
        let mut next = vec![0.0f64; k];
        for i in 0..k {
            let mut w_i = 0.0f64;
            let mut denom = 0.0f64;
            for j in 0..k {
                if i == j {
                    continue;
                }
                let wij = winrate[i][j].clamp(eps, 1.0 - eps);
                w_i += wij;
                denom += 1.0 / (p[i] + p[j]);
            }
            next[i] = (w_i / denom.max(1e-12)).max(1e-9);
        }
        // Normalize geometric mean to 1.0 for numerical stability
        let log_mean = next.iter().map(|v| v.ln()).sum::<f64>() / k as f64;
        let scale = log_mean.exp();
        let mut diff = 0.0f64;
        for i in 0..k {
            next[i] /= scale;
            diff += (next[i] - p[i]).abs();
        }
        p = next;
        if diff < 1e-10 {
            break;
        }
    }

    p.iter().map(|&pi| 1500.0 + 400.0 * pi.log10()).collect()
}

/// Compute symmetric two-player zero-sum Nash equilibrium via Hedge / Multiplicative Weights
/// Update (time-averaged regret minimization). Returns `(nash_distribution, exploitability)`.
pub fn solve_zero_sum_nash(winrate: &[Vec<f64>], iterations: usize) -> (Vec<f64>, f64) {
    let k = winrate.len();
    if k == 0 {
        return (Vec::new(), 0.0);
    }
    if k == 1 {
        return (vec![1.0], 0.0);
    }

    let t = iterations.max(500);
    let eta = (2.0 * (k as f64).ln() / t as f64).sqrt().max(0.05);
    let mut log_w = vec![0.0f64; k];
    let mut avg_x = vec![0.0f64; k];

    for _ in 0..t {
        // Softmax weights -> current mixed strategy x
        let max_lw = log_w.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut x = vec![0.0f64; k];
        let mut sum = 0.0f64;
        for i in 0..k {
            x[i] = (log_w[i] - max_lw).exp();
            sum += x[i];
        }
        for i in 0..k {
            x[i] /= sum;
            avg_x[i] += x[i];
        }

        // Payoff vector u_i = sum_j (2 * M[i][j] - 1) * x_j
        for i in 0..k {
            let mut u_i = 0.0f64;
            for j in 0..k {
                let a_ij = 2.0 * winrate[i][j] - 1.0;
                u_i += a_ij * x[j];
            }
            log_w[i] += eta * u_i;
        }
    }

    let inv_t = 1.0 / t as f64;
    for v in &mut avg_x {
        *v *= inv_t;
    }

    // Exploitability = max_i (A * avg_x)_i (>= 0 for skew-symmetric A)
    let mut max_br = 0.0f64;
    for row in winrate.iter().take(k) {
        let mut val = 0.0f64;
        for j in 0..k {
            val += (2.0 * row[j] - 1.0) * avg_x[j];
        }
        if val > max_br {
            max_br = val;
        }
    }

    (avg_x, max_br.max(0.0))
}

/// Compute AlphaRank stationary distribution (Omidshafiei et al. 2019) for a symmetric 2-player game.
pub fn solve_alpharank(winrate: &[Vec<f64>], alpha: f64, pop_m: usize) -> Vec<f64> {
    let k = winrate.len();
    if k == 0 {
        return Vec::new();
    }
    if k == 1 {
        return vec![1.0];
    }

    let m = pop_m.max(5) as f64;
    let inv_km1 = 1.0 / (k - 1) as f64;
    let mut c = vec![vec![0.0f64; k]; k];

    for i in 0..k {
        let mut row_off_diag = 0.0f64;
        for j in 0..k {
            if i == j {
                continue;
            }
            // Fixation probability of mutant j invading resident population i
            // Selection advantage d = payoff(j vs i) - payoff(i vs j) = 2*M[j][i] - 1
            let d = winrate[j][i] - winrate[i][j];
            let rho = if d.abs() < 1e-8 {
                1.0 / m
            } else {
                let x = -alpha * d;
                // Numerically stable (1 - exp(x)) / (1 - exp(m * x))
                if x < 0.0 {
                    // j has advantage (d > 0)
                    let num = 1.0 - x.exp();
                    let den = 1.0 - (m * x).exp();
                    (num / den.max(1e-15)).clamp(0.0, 1.0)
                } else {
                    // j is at disadvantage (d < 0): multiply top & bottom by exp(-m*x)
                    let emx = (-m * x).exp();
                    let num = ((-x * (m - 1.0)).exp() - emx).max(0.0);
                    let den = (1.0 - emx).max(1e-15);
                    (num / den).clamp(0.0, 1.0)
                }
            };
            c[i][j] = inv_km1 * rho;
            row_off_diag += c[i][j];
        }
        c[i][i] = (1.0 - row_off_diag).max(0.0);
    }

    // Power iteration for left eigenvector pi * C = pi
    let mut pi = vec![1.0 / k as f64; k];
    for _ in 0..20_000 {
        let mut next = vec![0.0f64; k];
        for i in 0..k {
            for j in 0..k {
                next[j] += pi[i] * c[i][j];
            }
        }
        let sum: f64 = next.iter().sum();
        if sum > 0.0 {
            for v in &mut next {
                *v /= sum;
            }
        }
        let l1: f64 = pi.iter().zip(next.iter()).map(|(a, b)| (a - b).abs()).sum();
        pi = next;
        if l1 < 1e-11 {
            break;
        }
    }

    pi
}

fn shannon_entropy(dist: &[f64]) -> f64 {
    dist.iter()
        .filter(|&&p| p > 1e-12)
        .map(|&p| -p * p.ln())
        .sum()
}

fn detect_rps_cycles(matrix_pct: &[Vec<f64>], builds: &[MetaBuildEntry]) -> Vec<String> {
    let k = matrix_pct.len();
    let mut cycles = Vec::new();
    let thresh = 54.0;
    for a in 0..k {
        for b in (a + 1)..k {
            for c in (b + 1)..k {
                if matrix_pct[a][b] >= thresh
                    && matrix_pct[b][c] >= thresh
                    && matrix_pct[c][a] >= thresh
                {
                    cycles.push(format!(
                        "#{} > #{} > #{} > #{} ({:.0}%/{:.0}%/{:.0}%)",
                        builds[a].rank,
                        builds[b].rank,
                        builds[c].rank,
                        builds[a].rank,
                        matrix_pct[a][b],
                        matrix_pct[b][c],
                        matrix_pct[c][a],
                    ));
                } else if matrix_pct[a][c] >= thresh
                    && matrix_pct[c][b] >= thresh
                    && matrix_pct[b][a] >= thresh
                {
                    cycles.push(format!(
                        "#{} > #{} > #{} > #{} ({:.0}%/{:.0}%/{:.0}%)",
                        builds[a].rank,
                        builds[c].rank,
                        builds[b].rank,
                        builds[a].rank,
                        matrix_pct[a][c],
                        matrix_pct[c][b],
                        matrix_pct[b][a],
                    ));
                }
            }
        }
    }
    cycles
}

#[allow(clippy::type_complexity)]
fn build_component_audits(
    data: &GameData,
    builds: &[MetaBuildEntry],
    tel: &ComponentTelemetryCollector,
    total_battles: usize,
) -> (
    Vec<ComponentAuditEntry>,
    Vec<ComponentAuditEntry>,
    Vec<ComponentAuditEntry>,
    Vec<ComponentAuditEntry>,
    Vec<ComponentAuditEntry>,
) {
    let total_sides = (total_battles * 2).max(1) as f64;
    let total_b = total_battles.max(1) as f64;

    // 1. All 24 Artifacts
    let mut artifact_audit: Vec<ComponentAuditEntry> = data
        .artifacts
        .artifacts
        .iter()
        .map(|a| {
            let st = tel.artifacts.get(&a.id).cloned().unwrap_or_default();
            let pick = (st.appearances as f64 / total_sides) * 100.0;
            let casts_pb = st.casts as f64 / total_b;
            let wr = if st.appearances > 0 {
                (st.wins / st.appearances as f64) * 100.0
            } else {
                0.0
            };
            let lift = if st.appearances > 0 { wr - 50.0 } else { 0.0 };
            let status = if st.casts == 0 {
                "零释放冷门(DEAD)"
            } else if casts_pb < 0.05 {
                "极低频释放"
            } else if lift >= 8.0 {
                "高胜率核心"
            } else {
                "正常活跃"
            }
            .to_string();
            ComponentAuditEntry {
                category: "artifact".into(),
                id: a.id.clone(),
                name: a.name.clone(),
                pick_rate_pct: round2(pick),
                nash_weighted_share_pct: round2(pick),
                casts_per_battle: Some(round2(casts_pb)),
                winrate_when_present_pct: round2(wr),
                winrate_lift_pct: round2(lift),
                status,
            }
        })
        .collect();
    artifact_audit.sort_by(|a, b| {
        b.casts_per_battle
            .unwrap_or(0.0)
            .total_cmp(&a.casts_per_battle.unwrap_or(0.0))
            .then_with(|| a.id.cmp(&b.id))
    });

    // 2. All 4 Enlightenment Schools
    let mut enlightenment_audit: Vec<ComponentAuditEntry> = data
        .enlightenment
        .schools
        .iter()
        .map(|s| {
            let sid = enlightenment_id(s.school);
            let st = tel.enlightenments.get(sid).cloned().unwrap_or_default();
            let pick = (st.appearances as f64 / total_sides) * 100.0;
            let nash_w: f64 = builds
                .iter()
                .filter(|b| genome_uses_school(&b.genome, s.school))
                .map(|b| b.nash_share_pct)
                .sum();
            let wr = if st.appearances > 0 {
                (st.wins / st.appearances as f64) * 100.0
            } else {
                0.0
            };
            let lift = if st.appearances > 0 { wr - 50.0 } else { 0.0 };
            let status = if nash_w >= 75.0 && lift >= 10.0 {
                "超模统治(OVERPOWERED)"
            } else if nash_w < 5.0 && lift < -4.0 {
                "弱势冷门(UNDERUSED)"
            } else {
                "均衡可选"
            }
            .to_string();
            ComponentAuditEntry {
                category: "enlightenment".into(),
                id: sid.to_string(),
                name: s.name.clone(),
                pick_rate_pct: round2(pick),
                nash_weighted_share_pct: round2(nash_w.min(100.0)),
                casts_per_battle: None,
                winrate_when_present_pct: round2(wr),
                winrate_lift_pct: round2(lift),
                status,
            }
        })
        .collect();
    enlightenment_audit.sort_by(|a, b| b.winrate_lift_pct.total_cmp(&a.winrate_lift_pct));

    // 3. All 18 Hero Talents
    let mut talent_audit: Vec<ComponentAuditEntry> = data
        .classes
        .classes
        .iter()
        .flat_map(|c| c.talents.iter())
        .map(|t| {
            let st = tel.talents.get(&t.id).cloned().unwrap_or_default();
            let pick = (st.appearances as f64 / total_sides) * 100.0;
            let wr = if st.appearances > 0 {
                (st.wins / st.appearances as f64) * 100.0
            } else {
                0.0
            };
            let lift = if st.appearances > 0 { wr - 50.0 } else { 0.0 };
            let status = if st.appearances == 0 {
                "零选取(DEAD)"
            } else if lift >= 8.0 {
                "强势天赋"
            } else if lift <= -8.0 {
                "偏弱分支"
            } else {
                "常规可用"
            }
            .to_string();
            ComponentAuditEntry {
                category: "talent".into(),
                id: t.id.clone(),
                name: t.name.clone(),
                pick_rate_pct: round2(pick),
                nash_weighted_share_pct: round2(pick),
                casts_per_battle: None,
                winrate_when_present_pct: round2(wr),
                winrate_lift_pct: round2(lift),
                status,
            }
        })
        .collect();
    talent_audit.sort_by(|a, b| b.winrate_lift_pct.total_cmp(&a.winrate_lift_pct));

    // 4. All 5 Summon Pet Archetypes
    let mut pet_audit: Vec<ComponentAuditEntry> = data
        .pets
        .archetypes
        .iter()
        .map(|p| {
            let st = tel.pets.get(&p.id).cloned().unwrap_or_default();
            let pick = (st.appearances as f64 / total_sides) * 100.0;
            let casts_pb = st.casts as f64 / total_b;
            let nash_w: f64 = builds
                .iter()
                .filter(|b| genome_starts_pet(&b.genome, &p.id))
                .map(|b| b.nash_share_pct)
                .sum();
            let wr = if st.appearances > 0 {
                (st.wins / st.appearances as f64) * 100.0
            } else {
                0.0
            };
            let lift = if st.appearances > 0 { wr - 50.0 } else { 0.0 };
            let status = if st.appearances == 0 {
                "零首发(DEAD)"
            } else if nash_w >= 75.0 && lift >= 10.0 {
                "超模统治(OVERPOWERED)"
            } else if casts_pb < 0.05 {
                "主动技极少释放"
            } else {
                "正常活跃"
            }
            .to_string();
            ComponentAuditEntry {
                category: "pet".into(),
                id: p.id.clone(),
                name: p.name.clone(),
                pick_rate_pct: round2(pick),
                nash_weighted_share_pct: round2(nash_w.min(100.0)),
                casts_per_battle: Some(round2(casts_pb)),
                winrate_when_present_pct: round2(wr),
                winrate_lift_pct: round2(lift),
                status,
            }
        })
        .collect();
    pet_audit.sort_by(|a, b| b.winrate_lift_pct.total_cmp(&a.winrate_lift_pct));

    // 5. All 10 Sub-Affixes
    let mut affix_audit: Vec<ComponentAuditEntry> = data
        .equipment
        .affix_pool
        .iter()
        .map(|af| {
            let st = tel.affixes.get(&af.id).cloned().unwrap_or_default();
            let pick = (st.appearances as f64 / total_sides) * 100.0;
            let wr = if st.appearances > 0 {
                (st.wins / st.appearances as f64) * 100.0
            } else {
                0.0
            };
            let lift = if st.appearances > 0 { wr - 50.0 } else { 0.0 };
            let status = if lift >= 5.0 {
                "高胜率词条"
            } else if lift <= -5.0 {
                "拖累词条"
            } else {
                "平稳词条"
            }
            .to_string();
            ComponentAuditEntry {
                category: "affix".into(),
                id: af.id.clone(),
                name: af.name.clone(),
                pick_rate_pct: round2(pick),
                nash_weighted_share_pct: round2(pick),
                casts_per_battle: None,
                winrate_when_present_pct: round2(wr),
                winrate_lift_pct: round2(lift),
                status,
            }
        })
        .collect();
    affix_audit.sort_by(|a, b| b.winrate_lift_pct.total_cmp(&a.winrate_lift_pct));

    (
        artifact_audit,
        enlightenment_audit,
        talent_audit,
        pet_audit,
        affix_audit,
    )
}

fn diagnose_meta_health(
    builds: &[MetaBuildEntry],
    n_eff: f64,
    artifacts: &[ComponentAuditEntry],
    enlightenments: &[ComponentAuditEntry],
    pets: &[ComponentAuditEntry],
) -> (String, Vec<MetaAlert>) {
    let mut alerts = Vec::new();
    let top = &builds[0];
    let second_elo = builds.get(1).map(|b| b.elo).unwrap_or(1500.0);
    let elo_gap = top.elo - second_elo;

    let dominated =
        top.nash_share_pct >= 70.0 || top.min_matchup_winrate_pct >= 62.0 || elo_gap >= 220.0;

    if dominated {
        alerts.push(MetaAlert {
            severity: "CRITICAL".into(),
            kind: "OVERPOWERED_DOMINANCE".into(),
            target: top.id.clone(),
            detail: format!(
                "发现无反制统治配装「{}」：Elo={:.0}（领先第2名 +{:.0}），Nash={:.1}%，AlphaRank={:.1}%，最差对局胜率仍达 {:.1}%",
                top.name,
                top.elo,
                elo_gap,
                top.nash_share_pct,
                top.alpharank_share_pct,
                top.min_matchup_winrate_pct,
            ),
        });
    }

    for e in enlightenments {
        if e.status.contains("OVERPOWERED") {
            alerts.push(MetaAlert {
                severity: "HIGH".into(),
                kind: "OVERPOWERED_ENLIGHTENMENT".into(),
                target: e.id.clone(),
                detail: format!(
                    "{} Nash 占比 {:.1}%，出场胜率 {:.1}% ({:+.1}%)",
                    e.name, e.nash_weighted_share_pct, e.winrate_when_present_pct, e.winrate_lift_pct
                ),
            });
        }
    }

    let dead_arts: Vec<&ComponentAuditEntry> = artifacts
        .iter()
        .filter(|a| a.casts_per_battle.unwrap_or(0.0) == 0.0)
        .collect();
    if !dead_arts.is_empty() {
        let names: Vec<String> = dead_arts.iter().map(|a| format!("{}({})", a.name, a.id)).collect();
        alerts.push(MetaAlert {
            severity: "WARN".into(),
            kind: "ZERO_CAST_ARTIFACTS".into(),
            target: format!("{}_artifacts", dead_arts.len()),
            detail: format!(
                "共 {} 件法器在全循环赛中 0 次释放（需检查触发条件/怒气消耗/AI 评分）：{}",
                dead_arts.len(),
                names.join(", ")
            ),
        });
    }

    for p in pets {
        if p.status.contains("DEAD") || p.status.contains("OVERPOWERED") {
            alerts.push(MetaAlert {
                severity: "WARN".into(),
                kind: "PET_BALANCE_ALERT".into(),
                target: p.id.clone(),
                detail: format!(
                    "{} 状态={}（选取率 {:.1}%，场均主动技 {:.2}）",
                    p.name,
                    p.status,
                    p.pick_rate_pct,
                    p.casts_per_battle.unwrap_or(0.0)
                ),
            });
        }
    }

    let verdict = if dominated {
        format!(
            "单极统治告警（UNCOUNTERED_DOMINANCE）：#1「{}」无解碾压（Nash {:.1}% / Elo {:.0}）",
            top.name, top.nash_share_pct, top.elo
        )
    } else if n_eff >= 2.5 && top.nash_share_pct < 55.0 {
        format!(
            "多元健康环境（HEALTHY_DIVERSE_META）：有效流派数 N_eff={:.2}，最高 Nash 占比仅 {:.1}%",
            n_eff, top.nash_share_pct
        )
    } else {
        format!(
            "轻度收敛环境（CONCENTRATED_META）：有效流派数 N_eff={:.2}，#1 占比 {:.1}%，建议关注头部流派微调",
            n_eff, top.nash_share_pct
        )
    };

    (verdict, alerts)
}

fn enlightenment_id(s: EnlightenmentSchool) -> &'static str {
    match s {
        EnlightenmentSchool::Yanyang => "enlighten_yanyang",
        EnlightenmentSchool::Jifeng => "enlighten_jifeng",
        EnlightenmentSchool::Qinglian => "enlighten_qinglian",
        EnlightenmentSchool::Youming => "enlighten_youming",
    }
}

fn genome_uses_school(g: &BuildGenome, school: EnlightenmentSchool) -> bool {
    match g.enlightenment {
        EnlightenmentMetaStyle::RoleDefault => true,
        EnlightenmentMetaStyle::AllJifeng6 => school == EnlightenmentSchool::Jifeng,
        EnlightenmentMetaStyle::AllYanyang6 => school == EnlightenmentSchool::Yanyang,
        EnlightenmentMetaStyle::AllYouming6 => school == EnlightenmentSchool::Youming,
        EnlightenmentMetaStyle::AllQinglian6 => school == EnlightenmentSchool::Qinglian,
        EnlightenmentMetaStyle::Hybrid4And2Speed => true,
    }
}

fn genome_starts_pet(g: &BuildGenome, pet_id: &str) -> bool {
    match g.pet_opening {
        PetOpeningStyle::RoleDefault => true,
        PetOpeningStyle::AllChiRush => pet_id == "pet_cangyuan_chi",
        PetOpeningStyle::AllFoxPerception => pet_id == "pet_jiuwei_fox",
        PetOpeningStyle::AllYunlingSpeed => pet_id == "pet_yunling",
        PetOpeningStyle::IronTurtleGolem => {
            pet_id == "pet_xuanjia_turtle" || pet_id == "pet_moyu_golem"
        }
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}
