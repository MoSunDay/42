//! Pure deterministic drill scenario, squad builders, and Chinese coach text formatters
//! for the 4 XianGuide teaching drills.

use std::collections::HashMap;

use game_core::artifacts::{ArtifactInstance, ArtifactLoadout};
use game_core::{compute_character_base_stats, BattleUnitInit};
use game_data::{ClassId, FormationPos, GameData, Grade, PartyEffectKind};
use shared_proto::{
    BattleSide, CharSnapshot, CombatStats, GameErrorCode, TurnCommand, UnitRef,
    WireGuideDecisionGrade,
};
use xianguide::telemetry::{CombatDecisionGrade, SplitBucket};

use crate::db::DbError;
use crate::pvp::rewards::build_hero_unit_init;

/// The 4 deterministic PVE teaching drills (zero PVP artifact charge cost, zero loss penalty).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideDrillKind {
    FirstSpar,
    ArtifactMed,
    FormationMarks,
    Graduation5v5,
}

pub fn parse_drill_kind(drill_id: &str) -> Result<GuideDrillKind, DbError> {
    match drill_id {
        "drill_first_spar" => Ok(GuideDrillKind::FirstSpar),
        "drill_artifact_med" => Ok(GuideDrillKind::ArtifactMed),
        "drill_formation_marks" => Ok(GuideDrillKind::FormationMarks),
        "drill_graduation_5v5" => Ok(GuideDrillKind::Graduation5v5),
        _ => Err(DbError::rejected(
            GameErrorCode::BadRequest,
            format!("未知教学演武副本: {drill_id}"),
        )),
    }
}

pub const fn drill_tag(kind: GuideDrillKind) -> u64 {
    match kind {
        GuideDrillKind::FirstSpar => 0x101,
        GuideDrillKind::ArtifactMed => 0x205,
        GuideDrillKind::FormationMarks => 0x306,
        GuideDrillKind::Graduation5v5 => 0x408,
    }
}

pub const fn drill_title_zh(kind: GuideDrillKind) -> &'static str {
    match kind {
        GuideDrillKind::FirstSpar => "论道演武教学首战",
        GuideDrillKind::ArtifactMed => "法器战意与抗药战术演练",
        GuideDrillKind::FormationMarks => "五人自由阵法协同演练",
        GuideDrillKind::Graduation5v5 => "5v5 新手毕业综合演武",
    }
}

/// Construct deterministic `TeamA` (player + companions) and `TeamB` (Novice foes) unit lists.
pub fn build_drill_units(
    data: &GameData,
    snap: &CharSnapshot,
    kind: GuideDrillKind,
) -> Vec<BattleUnitInit> {
    let mut art_ids = HashMap::new();
    let mut player = build_hero_unit_init(
        data,
        UnitRef {
            side: BattleSide::TeamA,
            slot: 0,
        },
        snap,
        &mut art_ids,
    );
    if kind == GuideDrillKind::ArtifactMed {
        player.initial_rage = 150;
        let mut loadout = ArtifactLoadout::new();
        if let Ok(drum) =
            ArtifactInstance::new(data, 900_001, "art_cangqiong_drum", Grade::Ding, 6)
        {
            let _ = loadout.equip(data, drum, 0);
        }
        player.artifacts = loadout;
    }
    if matches!(
        kind,
        GuideDrillKind::FormationMarks | GuideDrillKind::Graduation5v5
    ) {
        player = player
            .with_formation_pos(FormationPos::default_for_slot(0))
            .with_party_effect(PartyEffectKind::Offense);
    }

    let (ally_classes, enemy_classes, enemy_scale): (&[ClassId], &[ClassId], f32) = match kind {
        GuideDrillKind::FirstSpar => (&[ClassId::Jishi], &[ClassId::Tianjian, ClassId::Xuanlei], 0.62),
        GuideDrillKind::ArtifactMed => (
            &[ClassId::Jishi, ClassId::Lingxu],
            &[ClassId::Tianjian, ClassId::Xuanlei, ClassId::Jishi],
            0.66,
        ),
        GuideDrillKind::FormationMarks => (
            &[ClassId::Jishi, ClassId::Lingxu, ClassId::Xuanlei, ClassId::Tianjian],
            &[
                ClassId::Lingxu,
                ClassId::Tianjian,
                ClassId::Xuanlei,
                ClassId::Jishi,
                ClassId::Tianjian,
            ],
            0.68,
        ),
        GuideDrillKind::Graduation5v5 => (
            &[ClassId::Jishi, ClassId::Lingxu, ClassId::Xuanlei, ClassId::Tianjian],
            &[
                ClassId::Lingxu,
                ClassId::Tianjian,
                ClassId::Xuanlei,
                ClassId::Jishi,
                ClassId::Xuanlei,
            ],
            0.74,
        ),
    };

    let mut units = vec![player];
    for (idx, &cls) in ally_classes.iter().enumerate() {
        let slot = (idx + 1) as u8;
        let stats = compute_character_base_stats(data, cls).unwrap_or_default();
        let mut ally = BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamA,
                slot,
            },
            format!("仙盟师兄{slot}"),
            cls,
            "hero_jianxiake",
            stats,
        );
        if kind == GuideDrillKind::FormationMarks {
            let eff = match slot {
                1 => PartyEffectKind::Vitality,
                2 => PartyEffectKind::Speed,
                _ => PartyEffectKind::DamageReduction,
            };
            ally = ally
                .with_formation_pos(FormationPos::default_for_slot(slot))
                .with_party_effect(eff);
        }
        units.push(ally);
    }

    for (idx, &cls) in enemy_classes.iter().enumerate() {
        let base = compute_character_base_stats(data, cls).unwrap_or_default();
        let scaled = scale_stats(base, enemy_scale);
        units.push(BattleUnitInit::hero(
            UnitRef {
                side: BattleSide::TeamB,
                slot: idx as u8,
            },
            format!("演武木偶{}", idx + 1),
            cls,
            "hero_lingxugong",
            scaled,
        ));
    }
    units
}

fn scale_stats(s: CombatStats, factor: f32) -> CombatStats {
    let sc = |v: u32| ((v as f32) * factor).round().max(1.0) as u32;
    CombatStats {
        hp: sc(s.hp),
        patk: sc(s.patk),
        pdef: sc(s.pdef),
        matk: sc(s.matk),
        mdef: sc(s.mdef),
        spd: sc(s.spd),
        ..s
    }
}

pub fn describe_command_zh(cmd: &TurnCommand) -> String {
    match cmd {
        TurnCommand::UseSkill { skill_id, .. } => format!("施放门派技能({skill_id})"),
        TurnCommand::UseArtifact { artifact_slot, .. } => format!("释放法器槽#{artifact_slot}"),
        TurnCommand::UseMedicine { medicine_id, .. } => format!("服用丹药({medicine_id})"),
        TurnCommand::SummonPet { loadout_slot } => format!("召唤替补灵兽#{loadout_slot}"),
        TurnCommand::Defend => "防御保命".into(),
        TurnCommand::Protect { .. } => "保护队友".into(),
        _ => "物理普攻".into(),
    }
}

pub fn build_attribution_zh(grade: CombatDecisionGrade, player: &str, oracle: &str) -> String {
    match grade {
        CombatDecisionGrade::Optimal => format!("执行「{player}」与教练最优解高度一致，节奏精准。"),
        CombatDecisionGrade::Good => format!("执行「{player}」收益稳健，也可考虑「{oracle}」。"),
        CombatDecisionGrade::Mistake => format!("「{player}」略逊于「{oracle}」，建议留意速度序与战意节奏。"),
        CombatDecisionGrade::Blunder => format!("关键失误：执行「{player}」错失战机，教练建议优先「{oracle}」。"),
    }
}

pub const fn to_wire_grade(g: CombatDecisionGrade) -> WireGuideDecisionGrade {
    match g {
        CombatDecisionGrade::Optimal => WireGuideDecisionGrade::Optimal,
        CombatDecisionGrade::Good => WireGuideDecisionGrade::Good,
        CombatDecisionGrade::Mistake => WireGuideDecisionGrade::Mistake,
        CombatDecisionGrade::Blunder => WireGuideDecisionGrade::Blunder,
    }
}

pub const fn grade_db_str(g: CombatDecisionGrade) -> &'static str {
    match g {
        CombatDecisionGrade::Optimal => "optimal",
        CombatDecisionGrade::Good => "good",
        CombatDecisionGrade::Mistake => "mistake",
        CombatDecisionGrade::Blunder => "blunder",
    }
}

pub const fn split_bucket_str(b: SplitBucket) -> &'static str {
    match b {
        SplitBucket::Train => "train",
        SplitBucket::Val => "val",
        SplitBucket::Test => "test",
    }
}
