#!/usr/bin/env bash
# Parse Rust syntax rather than truncating files at the first test item.
#
# Ratcheted rules compare against scripts/rust-architecture-check/baseline.txt.
# `--write-baseline` rewrites that file and the Tauri command-orphan baseline
# from the current tree, so one command regenerates both. Feature edges are held
# at zero, never baselined; the few allowed outright are in
# scripts/rust-architecture-check/feature-graph.txt.
# `--list <rule> [subject]` prints every site of a rule, baselined or not.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
status=0
cargo run --quiet --locked --manifest-path "$ROOT/scripts/rust-architecture-check/Cargo.toml" -- "$ROOT/crates/sourcework-desktop/src" "$ROOT/crates/sourcework-sync/src" --core "$ROOT/crates/sourcework-core/src" --library "$ROOT/crates/sourcework-http/src" --library "$ROOT/crates/sourcework-runtime/src" --library "$ROOT/crates/sourcework-audio/src" --library "$ROOT/crates/sourcework-backup/src" --library "$ROOT/crates/sourcework-explorer/src" --library "$ROOT/crates/sourcework-learning/src" --library "$ROOT/crates/sourcework-llm/src" --library "$ROOT/crates/sourcework-index/src" --library "$ROOT/crates/sourcework-indexing/src" --library "$ROOT/crates/sourcework-store/src" --library "$ROOT/crates/sourcework-git/src" --library "$ROOT/crates/sourcework-forge/src" --library "$ROOT/crates/sourcework-hub/src" --library "$ROOT/crates/sourcework-hub-server/src" --library "$ROOT/crates/sourcework-mcp/src" --library "$ROOT/crates/sourcework-mcp-stdio/src" --library "$ROOT/crates/sourcework-review/src" --library "$ROOT/crates/sourcework-web/src" --library "$ROOT/crates/sourcework-chat/src" "$@" || status=$?
for argument in "$@"; do
  if [[ "$argument" == "--write-baseline" ]]; then
    python3 "$ROOT/scripts/checks/check-tauri-command-inventory.py" --write-baseline || status=$?
  fi
done
exit "$status"
