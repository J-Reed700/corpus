//! Keeps `sqlx::migrate!` in `sourcework-runtime` (`cfg(test)` and `test-support`)
//! in sync whenever SQLite migration files are added or edited.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../sourcework-desktop/migrations");
}
