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

/// Whether `exe` is where Cargo puts the test programs it builds:
/// `target/<profile>/deps`, or `target/<profile>/build/<package>/<hash>/out`
/// with a newer Cargo. It starts the app itself from `target/<profile>`.
fn is_cargo_test_program(exe: &Path) -> bool {
    let folder_is = |levels_up: usize, name: &str| {
        exe.ancestors()
            .nth(levels_up)
            .and_then(Path::file_name)
            .is_some_and(|folder| folder == name)
    };
    folder_is(1, "deps") || (folder_is(1, "out") && folder_is(4, "build"))
}

/// Returns `true` when running inside a Cargo test binary so tests never
/// touch or prompt the user's real OS keyring unless `LATTICE_USE_OS_KEYRING`
/// is explicitly set.
pub fn should_isolate_os_keyring() -> bool {
    should_isolate_os_keyring_in_test(cfg!(test))
}

/// Same as [`should_isolate_os_keyring`], taking the caller's `cfg!(test)`
/// flag so downstream crates running their own unit tests still isolate when
/// `lattice-core` itself was compiled without `cfg(test)`.
pub fn should_isolate_os_keyring_in_test(cfg_test: bool) -> bool {
    let exe_path = std::env::current_exe().ok();
    should_isolate_for(
        std::env::var_os("LATTICE_USE_OS_KEYRING").is_some(),
        cfg_test,
        std::env::var_os("RUST_TEST_THREADS").is_some() || std::env::var_os("NEXTEST").is_some(),
        exe_path.as_deref(),
    )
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

        assert!(started_from("/repo/target/debug/deps/lattice-1234"));
        assert!(started_from(
            "/repo/target/debug/build/lattice-desktop/1234/out/lattice-1234"
        ));
        assert!(!started_from("/repo/target/debug/lattice-desktop"));
        assert!(!started_from("/home/me/out/lattice-desktop"));
        assert!(!started_from(
            "/Applications/Lattice.app/Contents/MacOS/lattice"
        ));
    }

    #[test]
    fn a_test_runner_is_enough_and_an_explicit_request_wins() {
        assert!(should_isolate_os_keyring());
        assert!(should_isolate_for(false, false, true, None));
        assert!(!should_isolate_for(
            true,
            true,
            true,
            Some(Path::new("/repo/target/debug/deps/lattice-1234"))
        ));
    }
}
