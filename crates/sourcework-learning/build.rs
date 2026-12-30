use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

fn fail(message: &str) -> ! {
    println!("cargo::error=learning-python lockfile error: {message}");
    process::exit(1);
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn main() {
    let manifest_dir = match env::var_os("CARGO_MANIFEST_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => fail("CARGO_MANIFEST_DIR is unset"),
    };
    let lock_path = manifest_dir.join("../../scripts/learning-python/learning-python.lock.json");
    println!("cargo::rerun-if-changed={}", lock_path.display());

    let raw = match fs::read_to_string(&lock_path) {
        Ok(content) => content,
        Err(error) => fail(&format!("cannot read {}: {error}", lock_path.display())),
    };
    let lock: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(error) => fail(&format!("invalid JSON in {}: {error}", lock_path.display())),
    };

    let version = match lock.pointer("/python/version").and_then(|v| v.as_str()) {
        Some(value) if !value.trim().is_empty() => value.trim(),
        _ => fail("scripts/learning-python/learning-python.lock.json is missing python.version"),
    };
    let wasm_sha256 = match lock
        .pointer("/artifacts/wasmSha256")
        .and_then(|v| v.as_str())
    {
        Some(value) if is_sha256_hex(value) => value,
        _ => {
            fail("scripts/learning-python/learning-python.lock.json must pin lowercase 64-hex artifacts.wasmSha256")
        }
    };
    let stdlib_sha256 = match lock
        .pointer("/artifacts/stdlibSha256")
        .and_then(|v| v.as_str())
    {
        Some(value) if is_sha256_hex(value) => value,
        _ => fail(
            "scripts/learning-python/learning-python.lock.json must pin lowercase 64-hex artifacts.stdlibSha256",
        ),
    };

    println!("cargo::rustc-env=SOURCEWORK_LEARNING_PYTHON_VERSION={version}");
    println!("cargo::rustc-env=SOURCEWORK_LEARNING_PYTHON_WASM_SHA256={wasm_sha256}");
    println!("cargo::rustc-env=SOURCEWORK_LEARNING_PYTHON_STDLIB_SHA256={stdlib_sha256}");
}
