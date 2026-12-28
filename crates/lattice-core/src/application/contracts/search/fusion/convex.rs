//! Score-aware and adaptive hybrid retrieval fusion.
//!
//! Implements two score-aware fusion methods alongside
//! [`super::ReciprocalRankFusion`]:
//!
//! 1. **Floor-to-max weighted blend** (Bruch, Gai & Ingber, *ACM TOIS* 2023):
//!    scales each branch's scores between its configured minimum floor (`0.0`
//!    for BM25, or the cosine cutoff for vector search) and its highest hit
//!    into `[0.0, 1.0]`, then takes a weighted sum.
//! 2. **Score-spread weight adjustment** (Shtok, Kurland & Carmel, *ACM TOIS*
//!    2012): measures the standard deviation of the top scaled scores in each
//!    branch. A sharp keyword peak (such as an exact ID like `TCK-4246`) paired
//!    with a flat vector list automatically gives keyword search more weight; a
//!    flat noisy keyword list paired with a standout semantic match keeps
//!    vector search in front.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::hash::Hash;

use super::{FusionResult, ReciprocalRankFusion, WeightedRanking};
use crate::shared::constants::DEFAULT_RRF_K;

/// Number of leading entries inspected when measuring how spread out a
/// branch's top scores are. Keeps the measure focused on the top candidates
/// rather than the long tail.
const SCORE_SPREAD_WINDOW: usize = 10;

/// Small baseline added to a branch's score spread before adjusting its weight.
/// Prevents a flat branch from dropping to zero weight.
const SCORE_SPREAD_SMOOTHING: f32 = 0.08;

/// Exponent applied to `(SCORE_SPREAD_SMOOTHING + spread)` when adjusting
/// branch weights. Sub-linear (`0.75`) so one extreme query outlier cannot
/// overwhelm the other branch.
const SCORE_SPREAD_EXPONENT: f32 = 0.75;

/// Assumed score spread for a single-hit branch (one unique match with no
/// competitors is as selective as a sharp multi-hit peak).
const SINGLE_HIT_SPREAD: f32 = 0.25;

/// Strategy used to combine multiple retrieval branches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FusionStrategy {
    /// Weighted reciprocal-rank fusion (`weight / (k + rank + 1)`).
    ReciprocalRank { k: f32 },
    /// Weighted reciprocal-rank fusion whose per-query branch weights adjust
    /// based on how spread out each branch's top scores are.
    AdaptiveReciprocalRank { k: f32 },
    /// Weighted sum of floor-to-max normalized scores.
    ConvexCombination,
    /// Weighted sum of floor-to-max normalized scores with score-spread weight
    /// adjustment.
    AdaptiveConvexCombination,
}

impl Default for FusionStrategy {
    fn default() -> Self {
        Self::AdaptiveReciprocalRank { k: DEFAULT_RRF_K }
    }
}

impl FusionStrategy {
    /// Return a copy of this strategy with `k` applied when it is a
    /// reciprocal-rank variant; score-based strategies are unchanged.
    #[must_use]
    pub fn with_rrf_k(self, k: f32) -> Self {
        match self {
            Self::ReciprocalRank { .. } => Self::ReciprocalRank { k },
            Self::AdaptiveReciprocalRank { .. } => Self::AdaptiveReciprocalRank { k },
            other => other,
        }
    }
}

/// One scored candidate inside a retrieval branch.
#[derive(Debug, Clone)]
pub struct ScoredEntry<Id> {
    pub id: Id,
    pub score: f32,
}

impl<Id> ScoredEntry<Id> {
    pub fn new(id: Id, score: f32) -> Self {
        Self { id, score }
    }
}

/// One retrieval branch carrying both its prior weight and its per-entry scores.
#[derive(Debug, Clone)]
pub struct ScoredBranch<Id> {
    pub weight: f32,
    /// Theoretical minimum of this branch's scoring function (for example the
    /// branch's configured cosine floor for dense search, or `0.0` for BM25).
    pub theoretical_min: f32,
    pub entries: Vec<ScoredEntry<Id>>,
}

impl<Id> ScoredBranch<Id> {
    pub fn new(weight: f32, theoretical_min: f32, entries: Vec<ScoredEntry<Id>>) -> Self {
        Self {
            weight,
            theoretical_min,
            entries,
        }
    }
}

/// Deduplicated branch entries paired with their original rank and score
/// scaled into `[0.0, 1.0]`.
type NormalizedBranch<Id> = Vec<(Id, usize, f32)>;

/// Scale deduplicated branch entries into `[0.0, 1.0]` relative to the
/// branch's configured minimum score floor and its highest observed score,
/// preserving input order (best score wins on duplicate ids).
fn scale_scores_from_floor<Id>(branch: &ScoredBranch<Id>) -> NormalizedBranch<Id>
where
    Id: Eq + Hash + Clone,
{
    let mut index_by_id: HashMap<&Id, usize> = HashMap::with_capacity(branch.entries.len());
    let mut entries: Vec<(Id, usize, f32)> = Vec::with_capacity(branch.entries.len());

    for (rank, entry) in branch.entries.iter().enumerate() {
        let score = if entry.score.is_finite() {
            entry.score
        } else {
            branch.theoretical_min
        };
        match index_by_id.entry(&entry.id) {
            Entry::Vacant(vacant) => {
                vacant.insert(entries.len());
                entries.push((entry.id.clone(), rank, score));
            }
            Entry::Occupied(occupied) => {
                if let Some((_, _, existing)) = entries.get_mut(*occupied.get()) {
                    if score > *existing {
                        *existing = score;
                    }
                }
            }
        }
    }

    let observed_max = entries
        .iter()
        .map(|(_, _, score)| *score)
        .fold(f32::NEG_INFINITY, f32::max);
    let denom = observed_max - branch.theoretical_min;

    for (_, _, raw) in &mut entries {
        *raw = if denom > f32::EPSILON {
            ((*raw - branch.theoretical_min) / denom).clamp(0.0, 1.0)
        } else if *raw > branch.theoretical_min {
            1.0
        } else {
            0.0
        };
    }

    entries
}

/// Standard deviation of the top scaled scores in `[0.0, 1.0]`.
fn top_score_spread<Id>(normalized: &[(Id, usize, f32)]) -> f32 {
    if normalized.is_empty() {
        return 0.0;
    }
    if normalized.len() == 1 {
        return SINGLE_HIT_SPREAD;
    }
    let window = normalized.len().min(SCORE_SPREAD_WINDOW);
    let mean = normalized
        .iter()
        .take(window)
        .map(|(_, _, s)| *s)
        .sum::<f32>()
        / (window as f32);
    let variance = normalized
        .iter()
        .take(window)
        .map(|(_, _, s)| {
            let d = *s - mean;
            d * d
        })
        .sum::<f32>()
        / (window as f32);
    variance.sqrt()
}

/// Scale branch scores from each branch's floor and compute either fixed or
/// score-spread-adjusted weights while preserving the sum of base weights.
fn prepare_weighted_branches<Id>(
    branches: &[ScoredBranch<Id>],
    adaptive: bool,
) -> (Vec<NormalizedBranch<Id>>, Vec<f32>)
where
    Id: Eq + Hash + Clone,
{
    let base_weights: Vec<f32> = branches.iter().map(|b| b.weight.max(0.0)).collect();
    let normalized: Vec<NormalizedBranch<Id>> =
        branches.iter().map(scale_scores_from_floor).collect();
    let weights = if adaptive {
        adaptive_weights(&base_weights, &normalized)
    } else {
        base_weights
    };
    (normalized, weights)
}

/// Adjust base branch weights using each branch's top-hit score spread while
/// preserving the sum of the base weights.
fn adaptive_weights<Id>(
    base_weights: &[f32],
    normalized_branches: &[NormalizedBranch<Id>],
) -> Vec<f32> {
    let base_sum: f32 = base_weights.iter().map(|w| w.max(0.0)).sum();
    let adjusted: Vec<f32> = base_weights
        .iter()
        .zip(normalized_branches.iter())
        .map(|(base, entries)| {
            let w = base.max(0.0);
            if w <= f32::EPSILON || entries.is_empty() {
                0.0
            } else {
                let spread = top_score_spread(entries);
                w * (SCORE_SPREAD_SMOOTHING + spread).powf(SCORE_SPREAD_EXPONENT)
            }
        })
        .collect();
    let adjusted_sum: f32 = adjusted.iter().sum();
    if adjusted_sum <= f32::EPSILON || base_sum <= f32::EPSILON {
        return base_weights.to_vec();
    }
    let scale = base_sum / adjusted_sum;
    adjusted.into_iter().map(|w| w * scale).collect()
}

fn unit_weights(weights: Vec<f32>) -> Vec<f32> {
    let total: f32 = weights.iter().sum();
    if total > f32::EPSILON {
        weights.into_iter().map(|w| w / total).collect()
    } else {
        weights
    }
}

/// Fuse scored branches as a weighted sum of floor-to-max scaled scores,
/// optionally adjusting branch weights by top-hit score spread.
fn fuse_weighted_scores<Id>(
    branches: Vec<ScoredBranch<Id>>,
    adaptive: bool,
) -> Vec<FusionResult<Id>>
where
    Id: Eq + Hash + Clone + Ord,
{
    let branch_count = branches.len();
    let (normalized, raw_weights) = prepare_weighted_branches(&branches, adaptive);
    let weights = unit_weights(raw_weights);

    let mut scores: HashMap<Id, (f32, usize, Vec<Option<usize>>)> = HashMap::new();
    for (branch_index, (entries, weight)) in normalized.into_iter().zip(weights).enumerate() {
        for (id, rank, norm_score) in entries {
            let entry = scores
                .entry(id)
                .or_insert_with(|| (0.0, rank, vec![None; branch_count]));
            entry.0 += weight * norm_score;
            entry.1 = entry.1.min(rank);
            if let Some(slot) = entry.2.get_mut(branch_index) {
                *slot = Some(rank);
            }
        }
    }

    let mut ranked: Vec<(usize, FusionResult<Id>)> = scores
        .into_iter()
        .map(|(id, (score, best_rank, branch_ranks))| {
            (
                best_rank,
                FusionResult {
                    id,
                    score,
                    branch_ranks,
                },
            )
        })
        .collect();
    let finite_score = |score: f32| {
        if score.is_finite() {
            score
        } else {
            f32::NEG_INFINITY
        }
    };
    ranked.sort_by(|(rank_a, a), (rank_b, b)| {
        finite_score(b.score)
            .total_cmp(&finite_score(a.score))
            .then_with(|| rank_a.cmp(rank_b))
            .then_with(|| a.id.cmp(&b.id))
    });
    ranked.into_iter().map(|(_, res)| res).collect()
}

/// Fuse scored branches using [`FusionStrategy`].
pub fn fuse_scored<Id>(
    strategy: FusionStrategy,
    branches: Vec<ScoredBranch<Id>>,
) -> Vec<FusionResult<Id>>
where
    Id: Eq + Hash + Clone + Ord,
{
    match strategy {
        FusionStrategy::ReciprocalRank { k } => {
            let rankings = branches
                .into_iter()
                .map(|b| {
                    WeightedRanking::new(b.weight, b.entries.into_iter().map(|e| e.id).collect())
                })
                .collect();
            ReciprocalRankFusion::new(k).fuse_ranked(rankings)
        }
        FusionStrategy::AdaptiveReciprocalRank { k } => {
            let (_normalized, weights) = prepare_weighted_branches(&branches, true);
            let rankings = branches
                .into_iter()
                .zip(weights)
                .map(|(b, w)| {
                    WeightedRanking::new(w, b.entries.into_iter().map(|e| e.id).collect())
                })
                .collect();
            ReciprocalRankFusion::new(k).fuse_ranked(rankings)
        }
        FusionStrategy::ConvexCombination => fuse_weighted_scores(branches, false),
        FusionStrategy::AdaptiveConvexCombination => fuse_weighted_scores(branches, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(weight: f32, items: &[(&str, f32)]) -> ScoredBranch<String> {
        ScoredBranch::new(
            weight,
            0.0,
            items
                .iter()
                .map(|(id, score)| ScoredEntry::new((*id).to_owned(), *score))
                .collect(),
        )
    }

    #[test]
    fn sharp_lexical_peak_beats_flat_dense_distractor_pool() {
        // Dense branch is nearly flat across distractors (0.64..0.60);
        // BM25 has a sharp exact-identifier peak on `exact_id`.
        let dense = branch(
            0.7,
            &[
                ("d1", 0.64),
                ("d2", 0.635),
                ("d3", 0.63),
                ("d4", 0.625),
                ("d5", 0.62),
                ("d6", 0.615),
                ("exact_id", 0.58),
            ],
        );
        let lexical = branch(
            0.3,
            &[
                ("exact_id", 1.0),
                ("other1", 0.18),
                ("other2", 0.15),
                ("other3", 0.14),
                ("other4", 0.12),
                ("other5", 0.10),
            ],
        );

        let adaptive_cc = fuse_scored(
            FusionStrategy::AdaptiveConvexCombination,
            vec![dense.clone(), lexical.clone()],
        );
        assert_eq!(adaptive_cc[0].id, "exact_id");

        let adaptive_rrf = fuse_scored(
            FusionStrategy::AdaptiveReciprocalRank { k: 10.0 },
            vec![dense, lexical],
        );
        assert_eq!(adaptive_rrf[0].id, "exact_id");
    }

    #[test]
    fn confident_dense_match_beats_flat_noisy_bm25_pool() {
        let dense = branch(
            0.7,
            &[
                ("paraphrase", 0.88),
                ("d2", 0.58),
                ("d3", 0.55),
                ("d4", 0.53),
                ("d5", 0.51),
            ],
        );
        let lexical = branch(
            0.3,
            &[
                ("noise1", 1.0),
                ("noise2", 0.97),
                ("noise3", 0.95),
                ("noise4", 0.93),
                ("noise5", 0.91),
            ],
        );

        for strategy in [
            FusionStrategy::ConvexCombination,
            FusionStrategy::AdaptiveConvexCombination,
            FusionStrategy::AdaptiveReciprocalRank { k: 10.0 },
        ] {
            let fused = fuse_scored(strategy, vec![dense.clone(), lexical.clone()]);
            assert_eq!(fused[0].id, "paraphrase", "failed for {strategy:?}");
        }
    }

    #[test]
    fn deterministic_tie_breaking_and_non_finite_safety() {
        let b = branch(1.0, &[("b", f32::NAN), ("a", 0.5), ("c", 0.5)]);
        let fused = fuse_scored(FusionStrategy::ConvexCombination, vec![b]);
        assert_eq!(fused[0].id, "a");
        assert_eq!(fused[1].id, "c");
        assert_eq!(fused[2].id, "b");
        assert!(fused.iter().all(|r| r.score.is_finite()));
    }
}
