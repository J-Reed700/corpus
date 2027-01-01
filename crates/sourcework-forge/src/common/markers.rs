//! Hidden marks on what Sourcework posts, so it can recognise its own work.
//!
//! A request that timed out may or may not have been taken. The only way to
//! tell, without posting a second copy, is to look at the forge for what the
//! first try would have left. So what Sourcework posts carries a Markdown
//! comment, invisible when rendered, that names it:
//!
//! - `<!-- sourcework-review:<token> -->` on a review's summary, where the token
//!   is made from the review's *submission* (the caller's identity for one
//!   submission, the same across its retries and new for the next), so a
//!   second review that merely looks like the first is not taken for it;
//! - `<!-- sourcework-comment:<id> -->` on a reply or a comment on a file, which
//!   the caller's local comment id names.
//!
//! Legacy `<!-- lattice-review:... -->` and `<!-- lattice-comment:... -->`
//! markers posted before the rebrand are still recognized by [`matches_marker`]
//! and stripped by [`strip_markers`].
//!
//! What a person reads back never shows them: [`strip_markers`] takes them out
//! of everything imported.

use crate::common::digest_of;

const REVIEW: &str = "<!-- sourcework-review:";
const COMMENT: &str = "<!-- sourcework-comment:";
const LEGACY_REVIEW: &str = "<!-- lattice-review:";
const LEGACY_COMMENT: &str = "<!-- lattice-comment:";
const OPENS: [&str; 2] = ["<!-- sourcework-", "<!-- lattice-"];
const CLOSE: &str = "-->";

/// The longest local id written into a marker as it is.
const LONGEST_PLAIN_ID: usize = 64;

/// The mark of one submission of a review.
pub(crate) fn review_marker(submission: &str) -> String {
    format!("{REVIEW}{} {CLOSE}", short_digest(submission))
}

/// The mark of one local comment.
pub(crate) fn comment_marker(local_id: &str) -> String {
    let plain = !local_id.is_empty()
        && local_id.len() <= LONGEST_PLAIN_ID
        && local_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    let token = if plain {
        local_id.to_owned()
    } else {
        // Anything that could end the comment early, or isn't short, is
        // named by a hash of it instead.
        format!("h-{}", short_digest(local_id))
    };
    format!("{COMMENT}{token} {CLOSE}")
}

/// `text` followed by `marker` on a line of its own, after a blank one.
pub(crate) fn with_marker(text: &str, marker: &str) -> String {
    if text.trim().is_empty() {
        marker.to_owned()
    } else {
        format!("{}\n\n{marker}", text.trim_end())
    }
}

/// Whether `text` contains `marker` or its pre-rebrand `<!-- lattice-... -->`
/// equivalent, so retries deduplicate against comments posted before and after
/// the rebrand alike.
pub(crate) fn matches_marker(text: &str, marker: &str) -> bool {
    if text.contains(marker) {
        return true;
    }
    if let Some(rest) = marker.strip_prefix(REVIEW) {
        return text.contains(&format!("{LEGACY_REVIEW}{rest}"));
    }
    if let Some(rest) = marker.strip_prefix(COMMENT) {
        return text.contains(&format!("{LEGACY_COMMENT}{rest}"));
    }
    false
}

/// `text` without Sourcework's markers (including legacy pre-rebrand markers),
/// and without the blank line they were put after. Text that holds none comes
/// back exactly as it was.
pub(crate) fn strip_markers(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    let mut stripped = false;
    while let Some((start, open)) = next_open(rest) {
        let (Some(before), Some(from)) = (rest.get(..start), rest.get(start..)) else {
            break;
        };
        kept.push_str(before);
        let marker_end = from.find(CLOSE).map(|at| at + CLOSE.len());
        match marker_end.and_then(|end| Some((end, from.get(..end)?))) {
            Some((end, marker)) if is_marker(marker) => {
                stripped = true;
                rest = from.get(end..).unwrap_or_default();
            }
            _ => {
                // Somebody else's comment that starts the same way: kept.
                kept.push_str(open);
                rest = from.get(open.len()..).unwrap_or_default();
            }
        }
    }
    kept.push_str(rest);
    if stripped {
        kept.trim_end().to_owned()
    } else {
        text.to_owned()
    }
}

fn next_open(text: &str) -> Option<(usize, &'static str)> {
    OPENS
        .iter()
        .filter_map(|&open| text.find(open).map(|start| (start, open)))
        .min_by_key(|&(start, _)| start)
}

/// A whole `<!-- sourcework-...: ... -->` or legacy `<!-- lattice-...: ... -->`
/// on one line.
fn is_marker(candidate: &str) -> bool {
    (candidate.starts_with(REVIEW)
        || candidate.starts_with(COMMENT)
        || candidate.starts_with(LEGACY_REVIEW)
        || candidate.starts_with(LEGACY_COMMENT))
        && !candidate.contains('\n')
}

fn short_digest(value: &str) -> String {
    let digest = digest_of(&value);
    digest.get(..16).unwrap_or(&digest).to_owned()
}

#[cfg(test)]
#[path = "markers_tests.rs"]
mod tests;
