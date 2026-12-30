//! The stated parameters of source trust, each with its derivation. Every
//! number the provenance rules compare against is a field here; none is an
//! unexplained literal at its use.

/// The trust policy's version: stamped on outcomes, receipts and the
/// calibration display. Bump it when a rule or parameter changes.
pub const TRUST_POLICY_VERSION: &str = "source-trust-v1";

/// The parameters (see `POLICY` for their values and derivations).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Policy {
    /// Phrase-overlap ratio at or above which two texts are treated as copies
    /// of each other (`shared_phrases / total_unique_phrases`).
    pub copy_overlap_threshold: f64,
    /// Fraction of one text's phrases found inside another at or above which
    /// the larger text is treated as containing a copy of the smaller.
    pub contained_copy_threshold: f64,
    /// Words per sliding phrase window when fingerprinting text.
    pub phrase_words: usize,
    /// Characters per sliding window for scripts without word breaks.
    pub phrase_chars: usize,
    /// Below this share of whitespace among a text's characters, the text is
    /// fingerprinted by characters instead of words.
    pub word_break_ratio: f64,
    /// The reliability a level must have, for a kind of claim, to be
    /// accepted as a claim's only support.
    pub accept_reliability: f64,
    /// Confidence level at which calibration treats a measured reliability as
    /// above or below `accept_reliability` and moves a trust threshold.
    pub bar_move_probability: f64,
    /// Starting weight (in equivalent verdicts) given to the default trust
    /// table before user verdicts outweigh it.
    pub baseline_verdict_weight: f64,
    pub version: &'static str,
}

/// The policy in force. Each value's derivation:
///
/// - `copy_overlap_threshold`, `contained_copy_threshold`: derived from the
///   labelled pairs in `evals/provenance/datasets/independence-pairs-v1.jsonl` by the
///   threshold sweep (`fixture_tests::the_copy_thresholds_are_the_sweeps_f1_optimum`):
///   the centre of the widest run of 0.01-grid thresholds with the highest F1
///   for "copy" (overlap ratio) and for "copy or contains" (contained ratio,
///   the larger of the two directions). The test fails if a constant drifts
///   from the data, and `results/independence-thresholds.json` records the
///   sweep.
/// - `phrase_words = 5`: five-word windows separate near-duplicate pages from
///   independent texts; shorter windows match common phrases between unrelated
///   texts, longer ones let a single edited word hide a copy.
/// - `phrase_chars = 5`: in scripts without word breaks five characters
///   span roughly two to three words, the same reach as five words.
/// - `word_break_ratio = 0.1`: space-separated scripts run at about one
///   whitespace per five to seven characters (15-20%); Chinese, Japanese
///   and Thai text runs near zero. One in ten sits between the two with a
///   wide margin either side.
/// - `accept_reliability = 0.9`: a level is accepted as a claim's only
///   support when nine claims in ten that it alone supports hold. A
///   published wrong claim costs the learner a misconception and the work
///   of unlearning it; a queued right claim costs the user one
///   confirmation. Accepting at reliability `r` is the cheaper choice when
///   `r * (cost of a queue) > (1 - r) * (cost of an error)`, so 0.9 states
///   that an error costs nine confirmations.
/// - `bar_move_probability = 0.9`: the confidence required before measured
///   reliability relaxes or tightens a trust threshold relative to
///   `accept_reliability`. One number for both directions, so thresholds move
///   on equally strong evidence either way; shown in Settings.
/// - `baseline_verdict_weight = 16.0`: each calibration cell starts with a
///   neutral baseline worth 16 verdicts centered at `accept_reliability`, so
///   before any user verdicts the default table stands unchanged. Sixteen is
///   the smallest whole weight where relaxing an empty cell takes 21 straight
///   held verdicts (matching a uniform start without prematurely tightening
///   accepted levels), while tightening an empty cell takes 2 straight
///   failures (under 1% chance if claims really hold 9 in 10 times). The
///   calibration tests derive both counts and pin this value.
pub const POLICY: Policy = Policy {
    copy_overlap_threshold: 0.64,
    contained_copy_threshold: 0.6,
    phrase_words: 5,
    phrase_chars: 5,
    word_break_ratio: 0.1,
    accept_reliability: 0.9,
    bar_move_probability: 0.9,
    baseline_verdict_weight: 16.0,
    version: TRUST_POLICY_VERSION,
};
