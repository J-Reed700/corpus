//! Integration test binary with `harness = false` so `fn main()` executes on
//! the process's single OS thread (no libtest worker threads) before calling
//! `limit_candle_threads()`, and because Candle sizes its barrier pool once
//! per process on first use.
#![allow(clippy::expect_used)]

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const CHILD_MODE_ENV: &str = "SOURCEWORK_CANDLE_THREADS_CHILD";

fn measure_barrier_pool_threads() -> usize {
    let threads = AtomicUsize::new(0);
    candle_core::utils::barrier_pool().execute(|_| {
        threads.fetch_add(1, Ordering::Relaxed);
    });
    threads.into_inner()
}

fn main() {
    let mode = std::env::var(CHILD_MODE_ENV).ok();
    match mode.as_deref() {
        Some("default") => {
            // Parent removed `CANDLE_NUM_THREADS` before exec; `harness = false`
            // guarantees `main` is still single-threaded with no libtest workers.
            // SAFETY: no other thread exists in this process yet.
            #[allow(unsafe_code)]
            unsafe {
                sourcework_audio::transcription::engine::limit_candle_threads();
            }
            assert_eq!(
                measure_barrier_pool_threads(),
                4,
                "expected limit_candle_threads() to cap Candle's barrier pool to 4 threads"
            );
        }
        Some("respect_existing") => {
            // Parent set `CANDLE_NUM_THREADS=2` before exec;
            // `limit_candle_threads()` must leave an explicit caller override untouched.
            // SAFETY: no other thread exists in this process yet.
            #[allow(unsafe_code)]
            unsafe {
                sourcework_audio::transcription::engine::limit_candle_threads();
            }
            assert_eq!(
                measure_barrier_pool_threads(),
                2,
                "expected limit_candle_threads() to preserve an existing CANDLE_NUM_THREADS override"
            );
        }
        Some(other) => {
            assert_eq!(other, "", "unexpected {CHILD_MODE_ENV} value: {other}");
        }
        None => {
            let exe = std::env::current_exe().expect("locate current test executable");

            let default_status = Command::new(&exe)
                .env_remove("CANDLE_NUM_THREADS")
                .env(CHILD_MODE_ENV, "default")
                .status()
                .expect("spawn candle_threads default child process");
            assert!(
                default_status.success(),
                "candle_threads default child failed with {default_status}"
            );

            let override_status = Command::new(&exe)
                .env("CANDLE_NUM_THREADS", "2")
                .env(CHILD_MODE_ENV, "respect_existing")
                .status()
                .expect("spawn candle_threads respect_existing child process");
            assert!(
                override_status.success(),
                "candle_threads respect_existing child failed with {override_status}"
            );
        }
    }
}
