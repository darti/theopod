use super::*;

const A: SubscriptionId = SubscriptionId(1);
const B: SubscriptionId = SubscriptionId(2);

#[test]
fn push_new_show_queues_and_cuts() {
    let mut walks = FirstWalks::new();

    assert_eq!(walks.push(A), Queued::New);

    assert!(walks.waiting());
    assert!(walks.cutting());
}

// Regression (t-480): a repeated follow of a queued show raised the cut
// again; a cut left after the queue emptied cut every later job.
#[test]
fn push_queued_show_neither_queues_nor_cuts() {
    let mut walks = FirstWalks::new();
    walks.push(A);
    walks.take_cut();

    assert_eq!(walks.push(A), Queued::Already);

    assert!(!walks.cutting());
}

#[test]
fn push_full_queue_reports_full() {
    let mut walks = FirstWalks::new();
    for show in 1..=MAX_FIRST_WALKS as u64 {
        walks.push(SubscriptionId(show));
    }

    assert_eq!(walks.push(SubscriptionId(99)), Queued::Full);
}

// Regression (t-480): following a second show cut the first one's walk,
// which started over from its first page.
#[test]
fn push_during_first_walk_does_not_cut_it() {
    let mut walks = FirstWalks::new();
    walks.push(A);
    walks.take_cut();
    assert_eq!(walks.start(), Some(A));

    assert_eq!(walks.push(B), Queued::New);

    assert!(!walks.cutting());
}

#[test]
fn settle_walked_show_leaves_queue_for_next() {
    let mut walks = FirstWalks::new();
    walks.push(A);
    walks.push(B);
    walks.start();

    assert_eq!(walks.settle(A, Walk::Walked), Settled::Done);

    assert_eq!(walks.start(), Some(B));
}

// Regression (t-480): a show whose first walk always failed stayed first
// forever, blocking downloads and the full sync.
#[test]
fn settle_failing_show_dropped_after_max_attempts() {
    let mut walks = FirstWalks::new();
    walks.push(A);
    walks.push(B);
    for _ in 1..MAX_FIRST_ATTEMPTS {
        assert_eq!(walks.start(), Some(A));
        assert_eq!(walks.settle(A, Walk::Failed), Settled::Retry);
    }

    walks.start();
    assert_eq!(walks.settle(A, Walk::Failed), Settled::Dropped);

    assert_eq!(walks.start(), Some(B));
    walks.settle(B, Walk::Failed);
    assert_eq!(walks.start(), Some(B), "failures count per show");
}

#[test]
fn settle_cut_walk_retries_uncounted() {
    let mut walks = FirstWalks::new();
    walks.push(A);
    for _ in 0..MAX_FIRST_ATTEMPTS {
        walks.start();
        assert_eq!(walks.settle(A, Walk::Cut), Settled::Retry);
    }

    walks.start();
    assert_eq!(walks.settle(A, Walk::Failed), Settled::Retry);
}

#[test]
fn settle_other_show_changes_nothing() {
    let mut walks = FirstWalks::new();
    walks.push(A);
    walks.start();

    assert_eq!(walks.settle(B, Walk::Walked), Settled::Done);

    assert_eq!(walks.start(), Some(A));
}

#[test]
fn take_cut_clears_cut() {
    let mut walks = FirstWalks::new();
    walks.push(A);

    assert!(walks.take_cut());

    assert!(!walks.cutting());
    assert!(!walks.take_cut());
}
