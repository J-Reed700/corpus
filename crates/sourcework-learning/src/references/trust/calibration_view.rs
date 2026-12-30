//! The bars in force, as Settings shows them (§13): for every claim kind,
//! each level with its verdicts, whether it is accepted alone and since
//! when, every automatic change with its numbers, and the stated policy
//! parameters with their derivations (`domain::provenance::policy`).
//!
//! The bars, their changes and the verdict counts are read through
//! [`super::calibration::view`], the loader the gate reads its bars from.

use super::calibration;
use super::dto_map;
use crate::dto::{LearningSourceTrustCalibrationDto, LearningTrustPolicyParameterDto};
use sourcework_core::domain::provenance::{Policy, POLICY};
use sourcework_core::shared::error::Result;
use sourcework_core::shared::persistence::Database;

/// The parameters calibration and the copy rule compare against, each with
/// the derivation `policy.rs` states for it.
fn parameters(policy: &Policy) -> Vec<LearningTrustPolicyParameterDto> {
    let parameter = |name: &str, value: f64, derivation: &str| LearningTrustPolicyParameterDto {
        name: name.to_owned(),
        value,
        derivation: derivation.to_owned(),
    };
    vec![
        parameter(
            "accept_reliability",
            policy.accept_reliability,
            "A level is accepted as a statement's only support when its statements hold this often. A wrong published statement costs a misconception to unlearn; a right statement held for review costs one confirmation. At 0.9 an error is weighed as nine confirmations.",
        ),
        parameter(
            "bar_move_probability",
            policy.bar_move_probability,
            "How sure calibration must be that a level's reliability is above (relax) or below (tighten) the target before it moves a bar. One number for both directions, so bars move on equally strong evidence either way.",
        ),
        parameter(
            "baseline_verdict_weight",
            policy.baseline_verdict_weight,
            "Each cell starts as if it had this many verdicts at exactly the target, so the design's table stands until your verdicts outweigh it: relaxing an empty cell takes 21 straight held statements, tightening it two straight failures.",
        ),
        parameter(
            "copy_overlap_threshold",
            policy.copy_overlap_threshold,
            "Two texts whose shared-phrase overlap is at or above this threshold are treated as copies of each other; the F1-optimal threshold on the labelled independence pairs.",
        ),
        parameter(
            "contained_copy_threshold",
            policy.contained_copy_threshold,
            "A text containing this fraction of another's phrases is treated as holding a copy of it; the F1-optimal threshold on the labelled independence pairs.",
        ),
    ]
}

pub async fn calibration(database: &Database) -> Result<LearningSourceTrustCalibrationDto> {
    let view = calibration::view(database).await?;
    Ok(LearningSourceTrustCalibrationDto {
        policy_version: view.bars.policy.clone(),
        parameters: parameters(&POLICY),
        kinds: view
            .bars
            .bars
            .iter()
            .map(|bar| dto_map::kind_bar(bar, &view.calibration, &POLICY))
            .collect(),
        changes: view.changes.iter().map(dto_map::bar_change).collect(),
        verdicts: u32::try_from(view.verdicts).unwrap_or(u32::MAX),
    })
}

#[cfg(test)]
#[path = "calibration_view_tests.rs"]
mod tests;
