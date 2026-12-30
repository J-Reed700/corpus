//! Reads the app's own environment variables.
//!
//! They were called `SOURCEWORK_*` until the app was renamed. The old names still
//! work: ignoring `SOURCEWORK_HOME` would open the user's main library from a copy
//! of the app that was told to keep to a folder of its own.

use std::ffi::OsString;

const PREFIX: &str = "SOURCEWORK_";
const OLD_PREFIX: &str = "SOURCEWORK_";

/// The value of `name` (`SOURCEWORK_*`), else of the same variable under its
/// old name.
pub fn var_os(name: &str) -> Option<OsString> {
    read(name, |variable| std::env::var_os(variable))
}

/// [`var_os`] as text; `None` when it is not valid UTF-8.
pub fn var(name: &str) -> Option<String> {
    var_os(name)?.into_string().ok()
}

fn read(name: &str, get: impl Fn(&str) -> Option<OsString>) -> Option<OsString> {
    get(name).or_else(|| get(&format!("{OLD_PREFIX}{}", name.strip_prefix(PREFIX)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_from(set: &[(&str, &str)], name: &str) -> Option<OsString> {
        read(name, |variable| {
            set.iter()
                .find(|(key, _)| *key == variable)
                .map(|(_, value)| OsString::from(value))
        })
    }

    #[test]
    fn the_old_name_is_read_only_when_the_new_one_is_not_set() {
        let old = ("SOURCEWORK_HOME", "/old");
        let new = ("SOURCEWORK_HOME", "/new");
        assert_eq!(read_from(&[old], "SOURCEWORK_HOME"), Some("/old".into()));
        assert_eq!(
            read_from(&[old, new], "SOURCEWORK_HOME"),
            Some("/new".into())
        );
        assert_eq!(read_from(&[], "SOURCEWORK_HOME"), None);
        assert_eq!(read_from(&[old], "OTHER_HOME"), None);
    }
}
