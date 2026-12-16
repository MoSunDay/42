//! Startup cross-reference and redline validator for `newbie_guide.toml` + `newbie_guide/*.toml`.
//!
//! Enforces DAG acyclicity, unique chapter/step/kit IDs, quiz option bounds, bound-only
//! starter-kit anti-arbitrage rules, and 100% cross-table integrity against maps, classes,
//! activities, items, artifacts, enlightenment schools, and party formation effects.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use crate::guide_schema::{CompletionPredicate, GuideItemGrant, GuideStepSpec, NewbieGuideConfig};
use crate::validate::DataValidationError;
use crate::GameData;

const TABLE: &str = "newbie_guide.toml";

/// Validate the entire declarative newbie-guide configuration against `GameData`.
pub fn validate_newbie_guide(
    data: &GameData,
    all_map_ids: &HashSet<&str>,
    activity_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    let guide = &data.newbie_guide;
    if guide.schema_version == 0 {
        errors.push(DataValidationError::new(
            TABLE,
            "schema_version must be >= 1",
        ));
    }
    if guide.chapters.is_empty() || guide.steps.is_empty() {
        errors.push(DataValidationError::new(
            TABLE,
            "chapters and steps must both be non-empty",
        ));
        return;
    }

    let chapter_ids = check_unique_ids(
        guide.chapters.iter().map(|c| c.id.as_str()),
        "chapter",
        errors,
    );
    let step_ids = check_unique_ids(guide.steps.iter().map(|s| s.id.as_str()), "step", errors);
    let kit_ids = check_unique_ids(
        guide.starter_kits.iter().map(|k| k.id.as_str()),
        "starter_kit",
        errors,
    );

    validate_starter_kits(data, guide, errors);
    validate_steps(
        data,
        guide,
        &chapter_ids,
        &step_ids,
        &kit_ids,
        all_map_ids,
        activity_ids,
        errors,
    );
    validate_dag_acyclic(&guide.steps, errors);
}

fn check_unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    kind: &str,
    errors: &mut Vec<DataValidationError>,
) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if id.trim().is_empty() {
            errors.push(DataValidationError::new(TABLE, format!("empty {kind} id")));
        } else if !seen.insert(id) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("duplicate {kind} id '{id}'"),
            ));
        }
    }
    seen
}

fn validate_item_grants(
    data: &GameData,
    context: &str,
    grants: &[GuideItemGrant],
    require_bound: bool,
    errors: &mut Vec<DataValidationError>,
) {
    for g in grants {
        if g.count == 0 {
            errors.push(DataValidationError::new(
                TABLE,
                format!("{context}: item '{}' count must be >= 1", g.item_def_id),
            ));
        }
        if require_bound && !g.bound {
            errors.push(DataValidationError::new(
                TABLE,
                format!(
                    "{context}: starter kit item '{}' must enforce bound=true (anti-arbitrage)",
                    g.item_def_id
                ),
            ));
        }
        if data.items.resolve(&g.item_def_id).is_none() {
            errors.push(DataValidationError::new(
                TABLE,
                format!("{context}: unknown item_def_id '{}'", g.item_def_id),
            ));
        }
    }
}

fn validate_starter_kits(
    data: &GameData,
    guide: &NewbieGuideConfig,
    errors: &mut Vec<DataValidationError>,
) {
    for kit in &guide.starter_kits {
        let ctx = format!("starter_kit '{}'", kit.id);
        if kit.items.is_empty() {
            errors.push(DataValidationError::new(
                TABLE,
                format!("{ctx}: items must not be empty"),
            ));
        }
        validate_item_grants(data, &ctx, &kit.items, true, errors);
        validate_item_grants(data, &ctx, &kit.recovery_items, true, errors);
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_steps(
    data: &GameData,
    guide: &NewbieGuideConfig,
    chapter_ids: &BTreeSet<&str>,
    step_ids: &BTreeSet<&str>,
    kit_ids: &BTreeSet<&str>,
    all_map_ids: &HashSet<&str>,
    activity_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    let class_ids: HashSet<String> = data
        .classes
        .classes
        .iter()
        .map(|c| serde_plain_enum(&c.id))
        .collect();
    let artifact_ids: HashSet<&str> = data
        .artifacts
        .artifacts
        .iter()
        .map(|a| a.id.as_str())
        .collect();
    let enlighten_schools: HashSet<String> = data
        .enlightenment
        .schools
        .iter()
        .map(|s| serde_plain_enum(&s.school))
        .collect();
    let formation_effects: HashSet<String> = data
        .party_formation
        .effects
        .iter()
        .map(|e| serde_plain_enum(&e.id))
        .collect();
    let npc_ids: HashSet<&str> = data.npcs.npcs.iter().map(|n| n.id.as_str()).collect();

    let mut rule_ids = BTreeSet::new();
    let mut quiz_ids = BTreeSet::new();

    for step in &guide.steps {
        let ctx = format!("step '{}'", step.id);
        if !chapter_ids.contains(step.chapter_id.as_str()) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("{ctx}: unknown chapter_id '{}'", step.chapter_id),
            ));
        }
        if step.predicates.is_empty() {
            errors.push(DataValidationError::new(
                TABLE,
                format!("{ctx}: predicates must not be empty"),
            ));
        }
        for pre in &step.prereq_step_ids {
            if pre == &step.id {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("{ctx}: self-dependency forbidden"),
                ));
            } else if !step_ids.contains(pre.as_str()) {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("{ctx}: unknown prereq_step_id '{pre}'"),
                ));
            }
        }
        if let Some(kit_id) = &step.starter_kit_id {
            if !kit_ids.contains(kit_id.as_str()) {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("{ctx}: unknown starter_kit_id '{kit_id}'"),
                ));
            }
        }
        validate_item_grants(data, &ctx, &step.reward_items, false, errors);
        validate_step_predicates(step, all_map_ids, activity_ids, errors);
        validate_step_refs(
            step,
            all_map_ids,
            &class_ids,
            activity_ids,
            &artifact_ids,
            &enlighten_schools,
            &formation_effects,
            &npc_ids,
            errors,
        );
        if let Some(quiz) = &step.quiz_card {
            if !quiz_ids.insert(quiz.quiz_id.as_str()) {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("{ctx}: duplicate quiz_id '{}'", quiz.quiz_id),
                ));
            }
            if quiz.options_zh.len() < 2 || quiz.correct_option_idx >= quiz.options_zh.len() {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("{ctx}: quiz '{}' has invalid options or correct_option_idx", quiz.quiz_id),
                ));
            }
        }
        for triple in &step.ai_knowledge_triples {
            if !rule_ids.insert(triple.rule_id.as_str()) {
                errors.push(DataValidationError::new(
                    TABLE,
                    format!("{ctx}: duplicate ai_knowledge_triples rule_id '{}'", triple.rule_id),
                ));
            }
        }
    }
}

fn validate_step_predicates(
    step: &GuideStepSpec,
    all_map_ids: &HashSet<&str>,
    activity_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    for pred in &step.predicates {
        match pred {
            CompletionPredicate::EnteredMap { map_id } => {
                if !all_map_ids.contains(map_id.as_str()) {
                    errors.push(DataValidationError::new(
                        TABLE,
                        format!("step '{}': predicate entered_map references unknown map '{map_id}'", step.id),
                    ));
                }
            }
            CompletionPredicate::WildPetCaptured { map_id: Some(m) } => {
                if !all_map_ids.contains(m.as_str()) {
                    errors.push(DataValidationError::new(
                        TABLE,
                        format!("step '{}': predicate wild_pet_captured references unknown map '{m}'", step.id),
                    ));
                }
            }
            CompletionPredicate::ActivityProgressed { activity_id, .. } => {
                if !activity_ids.contains(activity_id.as_str()) {
                    errors.push(DataValidationError::new(
                        TABLE,
                        format!(
                            "step '{}': predicate activity_progressed references unknown activity '{activity_id}'",
                            step.id
                        ),
                    ));
                }
            }
            CompletionPredicate::QuizPassed { quiz_id } => {
                let matches = step
                    .quiz_card
                    .as_ref()
                    .is_some_and(|q| q.quiz_id == *quiz_id);
                if !matches {
                    errors.push(DataValidationError::new(
                        TABLE,
                        format!(
                            "step '{}': predicate quiz_passed '{quiz_id}' does not match step.quiz_card",
                            step.id
                        ),
                    ));
                }
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_step_refs(
    step: &GuideStepSpec,
    all_map_ids: &HashSet<&str>,
    class_ids: &HashSet<String>,
    activity_ids: &HashSet<&str>,
    artifact_ids: &HashSet<&str>,
    enlighten_schools: &HashSet<String>,
    formation_effects: &HashSet<String>,
    npc_ids: &HashSet<&str>,
    errors: &mut Vec<DataValidationError>,
) {
    check_refs(&step.id, "referenced_map_id", &step.referenced_map_ids, |v| all_map_ids.contains(v), errors);
    check_refs(&step.id, "referenced_class_id", &step.referenced_class_ids, |v| class_ids.contains(v), errors);
    check_refs(&step.id, "referenced_activity_id", &step.referenced_activity_ids, |v| activity_ids.contains(v), errors);
    check_refs(&step.id, "referenced_artifact_id", &step.referenced_artifact_ids, |v| artifact_ids.contains(v), errors);
    check_refs(&step.id, "referenced_enlightenment_school", &step.referenced_enlightenment_schools, |v| enlighten_schools.contains(v), errors);
    check_refs(&step.id, "referenced_formation_effect", &step.referenced_formation_effects, |v| formation_effects.contains(v), errors);
    check_refs(&step.id, "referenced_npc_id", &step.referenced_npc_ids, |v| npc_ids.contains(v), errors);
}

fn check_refs(
    step_id: &str,
    field: &str,
    values: &[String],
    exists: impl Fn(&str) -> bool,
    errors: &mut Vec<DataValidationError>,
) {
    for val in values {
        if !exists(val.as_str()) {
            errors.push(DataValidationError::new(
                TABLE,
                format!("step '{step_id}': unknown {field} '{val}'"),
            ));
        }
    }
}

fn validate_dag_acyclic(steps: &[GuideStepSpec], errors: &mut Vec<DataValidationError>) {
    let mut indegree: BTreeMap<&str, usize> = steps
        .iter()
        .map(|s| (s.id.as_str(), s.prereq_step_ids.len()))
        .collect();
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for step in steps {
        for pre in &step.prereq_step_ids {
            dependents
                .entry(pre.as_str())
                .or_default()
                .push(step.id.as_str());
        }
    }
    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter_map(|(&id, &deg)| (deg == 0).then_some(id))
        .collect();
    let mut visited = 0usize;
    while let Some(node) = queue.pop_front() {
        visited += 1;
        if let Some(children) = dependents.get(node) {
            for &child in children {
                if let Some(deg) = indegree.get_mut(child) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        queue.push_back(child);
                    }
                }
            }
        }
    }
    if visited != steps.len() {
        errors.push(DataValidationError::new(
            TABLE,
            "newbie guide prerequisite DAG contains a cycle",
        ));
    }
}

fn serde_plain_enum<T: serde::Serialize>(value: &T) -> String {
    toml::Value::try_from(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}
