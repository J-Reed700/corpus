//! Shared security primitives used across local server launchers and services.

use std::path::Path;

/// Mint a bearer token for one local server process.
///
/// 128 bits from the OS entropy source, hex-encoded so it can be spliced into
/// an `Authorization` header and an environment variable without escaping. A new
/// one per spawn means the window in which a leaked token is worth anything
/// closes when the process does.
pub fn new_api_token() -> String {
    use std::fmt::Write;

    let mut bytes = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut bytes);
    bytes.iter().fold(String::with_capacity(32), |mut out, b| {
        // Writing into a String cannot fail.
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn should_isolate_for(
    use_os_keyring_env: bool,
    cfg_test: bool,
    test_runner_env: bool,
    exe_path: Option<&Path>,
) -> bool {
    if use_os_keyring_env {
        return false;
    }
    if cfg_test || test_runner_env {
        return true;
    }
    exe_path.is_some_and(is_cargo_test_program)
}

fn is_cargo_hash(segment: &str) -> bool {
    segment.len() == 16
        && segment
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn has_cargo_hash_suffix(exe: &Path) -> bool {
    exe.file_stem()
        .and_then(|s| s.to_str())
        .and_then(|stem| stem.rsplit_once('-'))
        .is_some_and(|(name, hash)| !name.is_empty() && is_cargo_hash(hash))
}

/// Whether `exe` is a test program Cargo built. Regular binaries (including the
/// app itself) carry no Cargo hash suffix, so installed app paths cannot match
/// by accident.
pub fn is_cargo_test_program(exe: &Path) -> bool {
    cargo_test_programs_folder(exe).is_some()
}

/// The folder Cargo keeps all of a build's test programs in, when `exe` is one
/// of them: `target/<profile>/deps/<name>-<hash>`, or
/// `target/<profile>/build/<package>/<hash>/out/<name>-<hash>` with a newer
/// Cargo.
pub(crate) fn cargo_test_programs_folder(exe: &Path) -> Option<&Path> {
    if !has_cargo_hash_suffix(exe) {
        return None;
    }
    let folder = |levels_up: usize| exe.ancestors().nth(levels_up);
    let name = |levels_up: usize| folder(levels_up)?.file_name()?.to_str();
    if name(1) == Some("deps") {
        return folder(1);
    }
    let has_its_own_folder =
        name(1) == Some("out") && name(2).is_some_and(is_cargo_hash) && name(4) == Some("build");
    if has_its_own_folder {
        folder(4)
    } else {
        None
    }
}

/// Returns `true` when running inside a Cargo test binary so tests never
/// touch or prompt the user's real OS keyring unless `SOURCEWORK_USE_OS_KEYRING`
/// is explicitly set.
pub fn should_isolate_os_keyring() -> bool {
    should_isolate_os_keyring_in_test(cfg!(test))
}

/// Same as [`should_isolate_os_keyring`], taking the caller's `cfg!(test)`
/// flag so downstream crates running their own unit tests still isolate when
/// `sourcework-core` itself was compiled without `cfg(test)`.
pub fn should_isolate_os_keyring_in_test(cfg_test: bool) -> bool {
    let exe_path = std::env::current_exe().ok();
    should_isolate_for(
        crate::shared::environment::var_os("SOURCEWORK_USE_OS_KEYRING").is_some(),
        cfg_test,
        std::env::var_os("RUST_TEST_THREADS").is_some() || std::env::var_os("NEXTEST").is_some(),
        exe_path.as_deref(),
    )
}

/// Reads a secret from the name it was kept under while the app was called
/// Lattice, and moves it to today's. Secrets move when first asked for, not all
/// at the first start, because the system may ask the user about each one. One
/// that cannot be written yet is still returned, and moves another time.
pub fn take_former_secret<E>(
    read_former: impl FnOnce() -> Result<Option<String>, E>,
    write: impl FnOnce(&str) -> Result<(), E>,
    delete_former: impl FnOnce() -> Result<(), E>,
) -> Result<Option<String>, E>
where
    E: std::fmt::Display,
{
    let Some(secret) = read_former()? else {
        return Ok(None);
    };
    if let Err(error) = write(&secret).and_then(|()| delete_former()) {
        tracing::warn!(%error, "A saved secret keeps its former name for now");
    }
    Ok(Some(secret))
}

/// Deletes a secret from both the former and current keyring services without
/// short-circuiting on the former entry, so an ACL denial on an old Lattice
/// entry can never prevent deleting the active Sourcework secret.
pub fn delete_both_secrets<E>(
    delete_former: Option<impl FnOnce() -> Result<(), E>>,
    delete_current: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    let former_result = delete_former.map_or(Ok(()), |delete| delete());
    let current_result = delete_current();
    current_result.and(former_result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_tokens_are_unguessable_and_never_repeat() {
        let first = new_api_token();
        let second = new_api_token();

        assert_eq!(first.len(), 32, "128 bits of entropy, hex-encoded");
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(first, second, "a token is minted per spawn");
    }

    #[test]
    fn test_programs_stay_out_of_the_os_keyring_and_the_app_does_not() {
        let started_from =
            |exe: &str| should_isolate_for(false, false, false, Some(Path::new(exe)));

        assert!(started_from(
            "/repo/target/debug/deps/sourcework-0123456789abcdef"
        ));
        assert!(started_from(
            "/repo/target/debug/deps/sourcework-0123456789abcdef.exe"
        ));
        assert!(started_from(
            "/repo/target/debug/build/sourcework-desktop/0123456789abcdef/out/sourcework-0123456789abcdef"
        ));
        assert!(!started_from("/repo/target/debug/sourcework-desktop"));
        assert!(!started_from("/home/me/out/sourcework-desktop"));
        assert!(!started_from("/opt/deps/sourcework-desktop"));
        assert!(!started_from("/opt/build/org/app/out/sourcework-desktop"));
        assert!(!started_from(
            "/repo/target/debug/build/sourcework-desktop/0123456789abcdef/out/build_script_build"
        ));
        assert!(!started_from(
            "/Applications/Sourcework.app/Contents/MacOS/sourcework"
        ));
    }

    #[test]
    fn a_builds_test_programs_share_one_folder() {
        let folder = |exe: &'static str| cargo_test_programs_folder(Path::new(exe));

        assert_eq!(
            folder("/repo/target/debug/deps/sourcework-0123456789abcdef"),
            Some(Path::new("/repo/target/debug/deps"))
        );
        assert_eq!(
            folder("/repo/target/debug/build/sourcework-desktop/0123456789abcdef/out/sourcework-0123456789abcdef"),
            Some(Path::new("/repo/target/debug/build"))
        );
    }

    #[test]
    fn a_test_runner_is_enough_and_an_explicit_request_wins() {
        assert!(should_isolate_os_keyring());
        assert!(should_isolate_for(false, false, true, None));
        assert!(!should_isolate_for(
            true,
            true,
            true,
            Some(Path::new(
                "/repo/target/debug/deps/sourcework-0123456789abcdef"
            ))
        ));
    }

    #[test]
    fn a_former_secret_is_deleted_only_once_it_is_saved_again() {
        for (write, deleted) in [(Ok(()), true), (Err("locked"), false)] {
            let gone = std::cell::Cell::new(false);
            let secret = take_former_secret(
                || Ok(Some("key".to_owned())),
                |_| write,
                || {
                    gone.set(true);
                    Ok(())
                },
            );
            assert_eq!(secret, Ok(Some("key".to_owned())));
            assert_eq!(gone.get(), deleted);
        }
        // Not "no secret": the user may unlock the keyring and ask again.
        let locked = take_former_secret(|| Err("locked"), |_| Ok(()), || Ok(()));
        assert_eq!(locked, Err("locked"));
    }

    #[test]
    fn delete_both_secrets_deletes_current_even_when_former_fails() {
        let current_deleted = std::cell::Cell::new(false);
        let result: Result<(), &str> = delete_both_secrets(Some(|| Err("denied-old")), || {
            current_deleted.set(true);
            Ok(())
        });
        assert!(current_deleted.get());
        assert_eq!(result, Err("denied-old"));

        let both_ok: Result<(), &str> = delete_both_secrets(Some(|| Ok(())), || Ok(()));
        assert_eq!(both_ok, Ok(()));
    }
}
