//! The app keeps its secrets in a real OS keyring, and tests stay out of it.

/// A mock store in its place would silently lose secrets.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[test]
fn default_keyring_backend_is_persistent() {
    use keyring::credential::CredentialPersistence;
    let persistence = keyring::default::default_credential_builder().persistence();
    assert!(matches!(persistence, CredentialPersistence::UntilDelete));
}

/// The app's library knows it is under test only by how this program was
/// started: it was not compiled as a test itself. Check the path heuristic
/// directly too so CI (`NEXTEST=1`) cannot mask a Cargo layout change.
#[test]
fn a_test_program_stays_out_of_the_os_keyring() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    assert!(
        sourcework_core::shared::security::is_cargo_test_program(&exe),
        "Cargo test binary path `{}` is not recognized by is_cargo_test_program",
        exe.display(),
    );
    assert!(sourcework_core::shared::security::should_isolate_os_keyring());
    Ok(())
}
