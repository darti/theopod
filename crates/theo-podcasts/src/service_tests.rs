use super::*;
#[test]
fn continuous_data_cannot_starve_logs_or_control() {
    // Regression (t-110): each bounded data unit gives logs/control an admission point.
    let mut scheduler = Scheduler::default();
    assert_eq!(scheduler.next(true, true, true), Some(Work::Control));
    assert_eq!(scheduler.next(false, true, true), Some(Work::Log));
    assert_eq!(scheduler.next(false, true, true), Some(Work::Data));
    assert_eq!(scheduler.next(false, true, true), Some(Work::Log));
    assert_eq!(scheduler.next(true, true, true), Some(Work::Control));
    assert_eq!(scheduler.next(false, true, true), Some(Work::Data));
    assert_eq!(scheduler.next(false, false, false), None);
}
#[test]
fn offline_boot_and_duplicate_sync_triggers_never_start_parallel_jobs() {
    // Regression (t-110): missing setup/network stays offline; reconnect coalesces work.
    let mut state = Admission::default();
    state.request_sync();
    state.ready(false, true, true);
    assert!(!state.begin(Job::Sync));
    state.ready(true, true, false);
    assert!(!state.begin(Job::Sync));
    state.ready(true, true, true);
    assert!(state.begin(Job::Sync));
    state.request_sync();
    state.request_sync();
    assert!(!state.begin(Job::Sync));
    assert!(!state.begin(Job::Download));
    state.finish(false);
    assert!(state.begin(Job::Sync));
    state.finish(false);
    assert!(!state.begin(Job::Sync));
    assert!(state.begin(Job::Download));
    assert!(!state.begin(Job::Download));
}
#[test]
fn capacity_wait_requires_relevant_change_and_sleep_or_storage_failure_cancels_work() {
    // Regression (t-110): full media cannot spin on timer/reconnect, or block shutdown.
    let mut state = Admission::default();
    state.ready(true, true, true);
    assert!(state.begin(Job::Download));
    state.finish(true);
    assert!(!state.begin(Job::Download));
    state.ready(true, true, false);
    state.ready(true, true, true);
    state.request_sync();
    assert!(state.begin(Job::Sync));
    state.finish(false);
    assert!(!state.begin(Job::Download));
    state.space_changed();
    assert!(state.begin(Job::Download));
    assert!(state.stop());
    assert!(!state.begin(Job::Download));
    state.ready(true, true, true);
    assert!(!state.begin(Job::Sync));
    let mut state = Admission::default();
    state.ready(true, true, true);
    assert!(state.begin(Job::Download));
    state.storage_failed();
    state.ready(true, true, true);
    state.request_sync();
    assert!(!state.begin(Job::Sync));
    assert!(!state.begin(Job::Download));
}
#[test]
fn contention_releasing_caller_lets_a_waiter_take_the_lock() {
    // Regression (t-206): a download re-took the storage client lock with
    // no await point after releasing it, so FOLLOW waited 1.4 s to over
    // 2.5 s and timed out.
    use futures::{executor::LocalPool, lock::Mutex, task::LocalSpawnExt};
    use std::{cell::Cell, rc::Rc};
    let lock = Rc::new(Mutex::new(()));
    let contention = Rc::new(Contention::new());
    let rounds = Rc::new(Cell::new(0u32));
    let served_after = Rc::new(Cell::new(None));
    let mut pool = LocalPool::new();
    let spawner = pool.spawner();
    {
        let (lock, contention, rounds) = (lock.clone(), contention.clone(), rounds.clone());
        spawner
            .spawn_local(async move {
                for _ in 0..50 {
                    let guard = lock.lock().await;
                    // The storage round trip, holding the lock.
                    embassy_futures::yield_now().await;
                    drop(guard);
                    contention.yield_to_waiters(16).await;
                    rounds.set(rounds.get() + 1);
                }
            })
            .unwrap();
    }
    {
        let (lock, contention, rounds, served_after) = (
            lock.clone(),
            contention.clone(),
            rounds.clone(),
            served_after.clone(),
        );
        spawner
            .spawn_local(async move {
                let waiting = contention.enter();
                let _guard = lock.lock().await;
                drop(waiting);
                served_after.set(Some(rounds.get()));
            })
            .unwrap();
    }
    pool.run();
    assert!(
        served_after.get().is_some_and(|n| n <= 1),
        "waiter served after {:?} rounds",
        served_after.get()
    );
    assert_eq!(contention.waiters(), 0);
}
#[test]
fn contention_cancelled_waiter_stops_counting() {
    let contention = Contention::new();
    let waiting = contention.enter();
    assert_eq!(contention.waiters(), 1);
    drop(waiting);
    assert_eq!(contention.waiters(), 0);
    // No waiter: returns without yielding.
    futures::executor::block_on(contention.yield_to_waiters(16));
}
