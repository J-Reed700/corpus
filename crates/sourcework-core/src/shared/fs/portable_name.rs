//! File names that name one file on every platform Sourcework runs on.
//!
//! The library keeps its copies under these names, so a library folder can
//! move between machines and the Memory Hub can hand its files to any of them.
//! `sourcework-hub` states the same rule for names on the wire
//! (`ImportFilename`), because that crate depends on no other of Sourcework's;
//! `features/hub` tests that the two agree.

use super::cas_alias::MAX_FILENAME_BYTES;
use std::path::{Component, Path};

/// Characters a file name cannot hold on Windows, the path separators among
/// them.
const FORBIDDEN: [char; 9] = ['/', '\\', ':', '<', '>', '"', '|', '?', '*'];

/// One path segment that is a valid file name on every platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortableFileName(String);

impl PortableFileName {
    /// `name` as it is, or `None` when some platform could not hold it or
    /// would read it as something else (a path, a stream, a device).
    pub fn parse(name: &str) -> Option<Self> {
        let mut components = Path::new(name).components();
        let one_segment = matches!(
            (components.next(), components.next()),
            (Some(Component::Normal(_)), None)
        );
        let portable = one_segment
            && name.trim() == name
            && name.len() <= MAX_FILENAME_BYTES
            && !name.chars().any(is_forbidden)
            && !name.ends_with('.')
            && !is_windows_device(name);
        portable.then(|| Self(name.to_owned()))
    }

    /// `raw` rewritten into a portable name, unchanged when it already is one.
    /// `fallback`, rewritten the same way, is used when nothing of `raw` is
    /// left.
    pub fn cleaned(raw: &str, fallback: &str) -> Self {
        let name = [raw, fallback]
            .into_iter()
            .map(clean_segment)
            .find(|name| !name.is_empty())
            .unwrap_or_else(|| "_".to_owned());
        Self(name)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_forbidden(ch: char) -> bool {
    FORBIDDEN.contains(&ch) || ch.is_control()
}

/// Whether Windows reads `name` as a device (`CON`, `COM1`, …), which it does
/// in any letter case and whatever extension follows.
fn is_windows_device(name: &str) -> bool {
    const DEVICES: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem = name
        .split_once('.')
        .map_or(name, |(stem, _)| stem)
        .trim_end();
    DEVICES
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
}

/// A portable name made of `raw`, or empty when nothing of it is left.
fn clean_segment(raw: &str) -> String {
    let replaced: String = raw
        .trim()
        .chars()
        .map(|ch| if is_forbidden(ch) { '_' } else { ch })
        .collect();
    let name = fit(&replaced, MAX_FILENAME_BYTES);
    // Checked after cutting, which can turn `CON    ….txt` into a device name.
    if is_windows_device(&name) {
        format!("_{}", fit(&name, MAX_FILENAME_BYTES - 1))
    } else {
        name
    }
}

/// Cuts `name` to `max_bytes` on a char boundary, keeping its extension, and
/// drops the trailing dots and spaces that Windows would silently discard.
fn fit(name: &str, max_bytes: usize) -> String {
    let name = trim_end(name);
    if name.len() <= max_bytes {
        return name.to_owned();
    }
    // A suffix with spaces in it is the tail of a title, not an extension.
    if let Some((stem, extension)) = name.rsplit_once('.') {
        if !extension.contains(char::is_whitespace) {
            let stem = prefix_within(stem, max_bytes.saturating_sub(extension.len() + 1));
            if !stem.is_empty() {
                return format!("{stem}.{extension}");
            }
        }
    }
    trim_end(prefix_within(name, max_bytes)).to_owned()
}

fn trim_end(value: &str) -> &str {
    value.trim_end_matches(|ch: char| ch == '.' || ch.is_whitespace())
}

fn prefix_within(value: &str, max_bytes: usize) -> &str {
    let mut end = max_bytes.min(value.len());
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value.get(..end).unwrap_or_default()
}
