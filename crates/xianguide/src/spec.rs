//! Pure newbie guide spec parsing, DAG validation, and lookup helpers built directly
//! on `game_data::guide_schema` (single source of truth, zero duplicate structs).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub use game_data::{
    CompletionPredicate, GuideChapterSpec, GuideItemGrant, GuideStepSpec, KnowledgeTripleSpec,
    NewbieGuideConfig as GuideSpec, QuizCardSpec, StarterKitSpec,
};

use crate::error::GuideError;

/// Parse a standalone TOML text into [`GuideSpec`] and immediately validate all invariants.
pub fn parse_guide_spec_toml(raw: &str) -> Result<GuideSpec, GuideError> {
    let spec: GuideSpec = toml::from_str(raw).map_err(|e| GuideError::SpecParse(e.to_string()))?;
    validate_guide_spec(&spec)?;
    Ok(spec)
}

/// Validate chapters, steps, DAG acyclicity, quiz bounds, and starter-kit anti-arbitrage redlines.
pub fn validate_guide_spec(spec: &GuideSpec) -> Result<(), GuideError> {
    if spec.schema_version == 0 {
        return Err(GuideError::SpecInvariant(
            "schema_version must be >= 1".into(),
        ));
    }
    if spec.chapters.is_empty() || spec.steps.is_empty() {
        return Err(GuideError::SpecInvariant(
            "chapters and steps must both be non-empty".into(),
        ));
    }

    let chapter_ids = collect_unique_ids(spec.chapters.iter().map(|c| c.id.as_str()), "chapter")?;
    let step_ids = collect_unique_ids(spec.steps.iter().map(|s| s.id.as_str()), "step")?;
    let kit_ids =
        collect_unique_ids(spec.starter_kits.iter().map(|k| k.id.as_str()), "starter_kit")?;

    validate_starter_kits(&spec.starter_kits)?;
    validate_steps(spec, &chapter_ids, &step_ids, &kit_ids)?;
    validate_dag_acyclic(&spec.steps)?;
    Ok(())
}

fn collect_unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    kind: &str,
) -> Result<BTreeSet<&'a str>, GuideError> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if id.trim().is_empty() {
            return Err(GuideError::SpecInvariant(format!("empty {kind} id")));
        }
        if !seen.insert(id) {
            return Err(GuideError::SpecInvariant(format!(
                "duplicate {kind} id: {id}"
            )));
        }
    }
    Ok(seen)
}

fn validate_starter_kits(kits: &[StarterKitSpec]) -> Result<(), GuideError> {
    for kit in kits {
        for item in kit.items.iter().chain(kit.recovery_items.iter()) {
            if !item.bound {
                return Err(GuideError::SpecInvariant(format!(
                    "starter_kit '{}' item '{}' must be bound=true to block arbitrage",
                    kit.id, item.item_def_id
                )));
            }
            if item.count == 0 {
                return Err(GuideError::SpecInvariant(format!(
                    "starter_kit '{}' item '{}' count must be >= 1",
                    kit.id, item.item_def_id
                )));
            }
        }
    }
    Ok(())
}

fn validate_steps(
    spec: &GuideSpec,
    chapter_ids: &BTreeSet<&str>,
    step_ids: &BTreeSet<&str>,
    kit_ids: &BTreeSet<&str>,
) -> Result<(), GuideError> {
    for step in &spec.steps {
        if !chapter_ids.contains(step.chapter_id.as_str()) {
            return Err(GuideError::SpecInvariant(format!(
                "step '{}' references unknown chapter '{}'",
                step.id, step.chapter_id
            )));
        }
        if step.predicates.is_empty() {
            return Err(GuideError::SpecInvariant(format!(
                "step '{}' must declare at least one completion predicate",
                step.id
            )));
        }
        for prereq in &step.prereq_step_ids {
            if prereq == &step.id {
                return Err(GuideError::SpecInvariant(format!(
                    "step '{}' cannot depend on itself",
                    step.id
                )));
            }
            if !step_ids.contains(prereq.as_str()) {
                return Err(GuideError::SpecInvariant(format!(
                    "step '{}' references unknown prereq '{}'",
                    step.id, prereq
                )));
            }
        }
        if let Some(kit_id) = &step.starter_kit_id {
            if !kit_ids.contains(kit_id.as_str()) {
                return Err(GuideError::SpecInvariant(format!(
                    "step '{}' references unknown starter_kit '{}'",
                    step.id, kit_id
                )));
            }
        }
        if let Some(quiz) = &step.quiz_card {
            if quiz.options_zh.len() < 2 || quiz.correct_option_idx >= quiz.options_zh.len() {
                return Err(GuideError::SpecInvariant(format!(
                    "quiz '{}' in step '{}' has invalid options or correct_option_idx",
                    quiz.quiz_id, step.id
                )));
            }
        }
    }
    Ok(())
}

fn validate_dag_acyclic(steps: &[GuideStepSpec]) -> Result<(), GuideError> {
    let mut indegree: BTreeMap<&str, usize> = steps
        .iter()
        .map(|s| (s.id.as_str(), s.prereq_step_ids.len()))
        .collect();
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for step in steps {
        for prereq in &step.prereq_step_ids {
            dependents
                .entry(prereq.as_str())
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
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(child);
                    }
                }
            }
        }
    }

    if visited != steps.len() {
        return Err(GuideError::SpecInvariant(
            "guide step prerequisite DAG contains a cycle".into(),
        ));
    }
    Ok(())
}

/// Lookup a step specification by ID.
pub fn find_step<'a>(spec: &'a GuideSpec, step_id: &str) -> Option<&'a GuideStepSpec> {
    spec.steps.iter().find(|s| s.id == step_id)
}

/// Lookup a chapter specification by ID.
pub fn find_chapter<'a>(spec: &'a GuideSpec, chapter_id: &str) -> Option<&'a GuideChapterSpec> {
    spec.chapters.iter().find(|c| c.id == chapter_id)
}

/// Lookup a starter kit specification by ID.
pub fn find_starter_kit<'a>(spec: &'a GuideSpec, kit_id: &str) -> Option<&'a StarterKitSpec> {
    spec.starter_kits.iter().find(|k| k.id == kit_id)
}

/// Return all step IDs in canonical `(chapter.order, step.order, step.id)` display order.
pub fn ordered_step_ids(spec: &GuideSpec) -> Vec<String> {
    let chapter_order: BTreeMap<&str, u32> = spec
        .chapters
        .iter()
        .map(|c| (c.id.as_str(), c.order))
        .collect();
    let mut refs: Vec<&GuideStepSpec> = spec.steps.iter().collect();
    refs.sort_by(|a, b| {
        let ca = chapter_order.get(a.chapter_id.as_str()).copied().unwrap_or(u32::MAX);
        let cb = chapter_order.get(b.chapter_id.as_str()).copied().unwrap_or(u32::MAX);
        (ca, a.order, a.id.as_str()).cmp(&(cb, b.order, b.id.as_str()))
    });
    refs.into_iter().map(|s| s.id.clone()).collect()
}
