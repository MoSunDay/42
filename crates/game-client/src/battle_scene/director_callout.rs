//! Pure callout bubble resolver translating `ActionSequenceKind` into MengHuan/ShenWu labels.

use game_data::GameData;
use shared_proto::UnitRef;

use super::choreo_compiler::ActionSequenceKind;

/// Resolved callout descriptor `(actor, label, category, duration_sec)`.
pub(super) fn resolve_sequence_callout(
    kind: &ActionSequenceKind,
    total_duration_sec: f32,
    data: &GameData,
) -> Option<(UnitRef, String, &'static str, f32)> {
    let hold = (total_duration_sec * 0.72).clamp(1.10, 1.55);
    match kind {
        ActionSequenceKind::MeleeSingle {
            actor,
            skill_id: None,
            ..
        } => Some((*actor, "普通攻击".into(), "basic", 1.15)),
        ActionSequenceKind::MeleeMultiHit {
            actor,
            skill_id: None,
            ..
        } => Some((*actor, "物理连击".into(), "basic", 1.25)),
        ActionSequenceKind::MeleeSingle {
            actor,
            skill_id: Some(sid),
            ..
        }
        | ActionSequenceKind::MeleeMultiHit {
            actor,
            skill_id: Some(sid),
            ..
        }
        | ActionSequenceKind::SingleSpellOrSeal {
            actor,
            skill_id: sid,
            ..
        }
        | ActionSequenceKind::AoeWaveSpell {
            actor,
            skill_id: sid,
            ..
        } => {
            let lbl = super::pet_skill_lookup::resolve_any_skill_name(data, sid)
                .unwrap_or_else(|| sid.clone());
            Some((*actor, lbl, school_category(sid), hold))
        }
        ActionSequenceKind::TacticalArtifact {
            actor,
            artifact_id,
            ..
        } => {
            let lbl = data
                .artifact(artifact_id)
                .map(|x| x.name.clone())
                .unwrap_or_else(|| artifact_id.clone());
            Some((*actor, format!("法器·{lbl}"), "artifact", 1.55))
        }
        ActionSequenceKind::SummonOrMedicine {
            actor,
            is_summon: true,
            item_id,
        } => Some((*actor, format!("召唤·{item_id}"), "summon", 1.35)),
        ActionSequenceKind::SummonOrMedicine {
            actor,
            is_summon: false,
            item_id,
        } => {
            let mname = data
                .medicine(item_id)
                .map(|m| m.name.as_str())
                .unwrap_or(item_id.as_str());
            Some((*actor, format!("施药·{mname}"), "medicine", 1.20))
        }
        ActionSequenceKind::ActionBlocked { actor, reason } => {
            let lbl = match reason.as_str() {
                "resting" => "调息休息",
                "sealed_both" => "双封受阻",
                "sealed_magic" => "封法受阻",
                "sealed_artifact" => "禁器受阻",
                "sealed_medicine" => "封药受阻",
                _ => "行动受阻",
            };
            Some((*actor, lbl.into(), "blocked", 0.90))
        }
        ActionSequenceKind::StanceOrRetreat { actor, is_retreat } => {
            if *is_retreat {
                Some((*actor, "遁走撤退".into(), "blocked", 1.15))
            } else {
                Some((*actor, "防御架盾".into(), "basic", 0.85))
            }
        }
        ActionSequenceKind::TurnBanner { .. } | ActionSequenceKind::EndOfTurnGroup { .. } => None,
    }
}

fn school_category(skill_id: &str) -> &'static str {
    if skill_id.starts_with("lingxu") {
        "lingxu"
    } else if skill_id.starts_with("tianjian") {
        "tianjian"
    } else if skill_id.starts_with("xuanlei") {
        "xuanlei"
    } else if skill_id.starts_with("jishi") {
        "jishi"
    } else {
        "pet"
    }
}
