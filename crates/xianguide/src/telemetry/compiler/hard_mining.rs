//! Pure Hard-Example Mining turning real player wrong-quiz & high-regret drill telemetry
//! into bounded importance-weighted SFT fine-tuning subsets.

use serde::{Deserialize, Serialize};

use crate::telemetry::rule_kb_export::GuideReasoningSample;

/// Aggregated player failure telemetry per step/quiz used by [`mine_hard_examples`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuizErrorStat {
    pub step_id: String,
    pub quiz_id: Option<String>,
    pub wrong_count: u64,
    pub total_attempts: u64,
    pub avg_regret_pct: f32,
}

/// Hard-example oversampling record pairing a grounded SFT sample with an error-derived weight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HardExampleSample {
    pub sample: GuideReasoningSample,
    pub sample_weight: f32,
    pub observed_error_rate: f32,
    pub observed_attempts: u64,
    pub hard_reason_zh: String,
}

/// Pure Hard-Example Mining: selects SFT samples whose step/quiz exhibits player error rate
/// `>= min_error_rate` OR high combat regret `|avg_regret_pct| >= 8.0`, and assigns bounded
/// importance weights `[1.25, 6.0]` sorted deterministically by descending weight.
pub fn mine_hard_examples(
    corpus: &[GuideReasoningSample],
    stats: &[QuizErrorStat],
    min_error_rate: f32,
) -> Vec<HardExampleSample> {
    let mut mined = Vec::new();
    for st in stats {
        if st.total_attempts == 0 {
            continue;
        }
        let err_rate = (st.wrong_count as f32 / st.total_attempts as f32).clamp(0.0, 1.0);
        if err_rate < min_error_rate && st.avg_regret_pct.abs() < 8.0 {
            continue;
        }
        let weight = (1.0 + 3.0 * err_rate + (st.avg_regret_pct.abs() / 15.0)).clamp(1.25, 6.0);
        let reason = format!(
            "真实玩家答错率 {:.1}% ({}/{})，演武平均悔恨 {:.1}%",
            err_rate * 100.0,
            st.wrong_count,
            st.total_attempts,
            st.avg_regret_pct
        );
        for sample in corpus.iter().filter(|s| {
            s.step_id == st.step_id
                && st
                    .quiz_id
                    .as_ref()
                    .map(|q| s.sample_id.contains(q.as_str()) || s.step_id == st.step_id)
                    .unwrap_or(true)
        }) {
            mined.push(HardExampleSample {
                sample: sample.clone(),
                sample_weight: weight,
                observed_error_rate: err_rate,
                observed_attempts: st.total_attempts,
                hard_reason_zh: reason.clone(),
            });
        }
    }
    mined.sort_by(|a, b| {
        b.sample_weight
            .total_cmp(&a.sample_weight)
            .then_with(|| a.sample.sample_id.cmp(&b.sample.sample_id))
    });
    mined.dedup_by(|a, b| a.sample.sample_id == b.sample.sample_id);
    mined
}
