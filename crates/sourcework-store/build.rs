//! Keeps `sqlx::migrate!` in `sourcework-store` in sync whenever SQLite
//! migration files under `crates/sourcework-desktop/migrations` change.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../sourcework-desktop/migrations");
}
