use super::*;
use gix::sec::Trust;
use std::sync::{Arc, Barrier};

#[test]
fn only_a_repository_with_full_trust_follows_config_includes() {
    assert!(reading_permissions(Trust::Full, false).config.includes);
    assert!(!reading_permissions(Trust::Reduced, false).config.includes);
    assert!(reading_permissions(Trust::Full, true).config.includes);
    assert!(!reading_permissions(Trust::Reduced, true).config.includes);
}

#[test]
fn sequential_calls_reuse_a_single_warm_handle() {
    let dir = tempfile::tempdir().unwrap();
    let _init = gix::init(dir.path()).unwrap();
    let repo = GixRepository::open(dir.path(), true).unwrap();

    assert_eq!(repo.pool.idle_len(), 0);
    assert_eq!(repo.pool.created_count(), 0);

    for _ in 0..8 {
        let head = repo.head_state().unwrap();
        assert!(matches!(head, HeadState::Unborn { .. }));
        assert_eq!(repo.pool.idle_len(), 1);
    }

    assert_eq!(
        repo.pool.created_count(),
        1,
        "sequential calls must reuse the same warm handle instead of rebuilding caches"
    );
}

#[test]
fn concurrent_calls_run_in_parallel_and_cap_retained_idle_handles() {
    let dir = tempfile::tempdir().unwrap();
    let _init = gix::init(dir.path()).unwrap();
    let repo = Arc::new(GixRepository::open(dir.path(), true).unwrap());

    let workers = MAX_POOLED_HANDLES + 3;
    let barrier = Arc::new(Barrier::new(workers));
    let mut threads = Vec::with_capacity(workers);

    for _ in 0..workers {
        let repo = Arc::clone(&repo);
        let barrier = Arc::clone(&barrier);
        threads.push(std::thread::spawn(move || {
            repo.with_handle(|handle| {
                // All workers hold distinct handles simultaneously, proving
                // bursts above MAX_POOLED_HANDLES never deadlock or block.
                barrier.wait();
                assert!(handle.head().is_ok());
            });
        }));
    }

    for thread in threads {
        thread.join().unwrap();
    }

    assert_eq!(repo.pool.created_count(), workers);
    assert_eq!(
        repo.pool.idle_len(),
        MAX_POOLED_HANDLES,
        "excess transient handles must drop on release so idle cache RSS stays bounded"
    );

    // Subsequent sequential work reuses the pooled warm handles without allocating.
    let before = repo.pool.created_count();
    for _ in 0..6 {
        assert!(repo.head_state().is_ok());
    }
    assert_eq!(repo.pool.created_count(), before);
}

#[test]
fn panicking_call_drops_handle_without_poisoning_the_pool() {
    let dir = tempfile::tempdir().unwrap();
    let _init = gix::init(dir.path()).unwrap();
    let repo = GixRepository::open(dir.path(), true).unwrap();

    // Prime one handle in the pool.
    assert!(repo.head_state().is_ok());
    assert_eq!(repo.pool.idle_len(), 1);

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        repo.with_handle(|_handle| {
            panic!("simulated mid-operation panic");
        });
    }));
    assert!(outcome.is_err());
    assert_eq!(
        repo.pool.idle_len(),
        0,
        "handle held during a panic must be dropped rather than returned"
    );

    // Pool stays completely healthy afterwards.
    assert!(repo.head_state().is_ok());
    assert_eq!(repo.pool.idle_len(), 1);
}
