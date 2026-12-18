use super::*;

const BUSY: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(5);

fn at(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

fn record(state: &mut WalkState, reply: StepReply, asked: u32, now: u64) -> StepOutcome {
    state.record(reply, asked, at(now), BUSY, RETRY)
}

#[test]
fn walk_state_new_is_due_at_boot_to_resume_an_interrupted_walk() {
    let state = WalkState::default();
    assert!(state.due(0, at(0)));
}

#[test]
fn walk_state_done_without_steps_is_quiet_and_not_due_until_a_request() {
    let mut state = WalkState::default();
    assert_eq!(
        record(&mut state, StepReply::Done, 0, 0),
        StepOutcome::Quiet
    );
    assert!(!state.due(0, at(100)));
    assert!(state.due(1, at(100)), "a new request");
}

#[test]
fn walk_state_pending_steps_then_done_ends_the_walk_with_its_count() {
    let mut state = WalkState::default();
    assert_eq!(
        record(&mut state, StepReply::Pending, 1, 0),
        StepOutcome::Quiet
    );
    assert!(state.due(1, at(0)), "pending steps run back to back");
    record(&mut state, StepReply::Pending, 1, 0);
    assert_eq!(
        record(&mut state, StepReply::Done, 1, 0),
        StepOutcome::Ended(2)
    );
    assert!(!state.due(1, at(0)));
    record(&mut state, StepReply::Done, 2, 0);
    assert_eq!(
        record(&mut state, StepReply::Done, 2, 0),
        StepOutcome::Quiet,
        "the count restarts"
    );
}

// Regression (t-382): a request committed while its step ran is not lost:
// the `Done` answers the count read before asking, so the walk runs again.
#[test]
fn walk_state_done_for_an_older_request_stays_due() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Done, 1, 0);
    assert!(state.due(2, at(0)));
}

#[test]
fn walk_state_busy_pauses_until_the_delay_or_a_new_request() {
    let mut state = WalkState::default();
    assert_eq!(
        record(&mut state, StepReply::Busy, 1, 10),
        StepOutcome::FirstBusy
    );
    assert!(!state.due(1, at(11)));
    assert!(state.due(1, at(12)), "the pause ends");
    assert!(state.due(2, at(11)), "a new request skips the pause");
}

#[test]
fn walk_state_busy_reports_only_the_first_of_a_streak() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Busy, 1, 0);
    assert_eq!(
        record(&mut state, StepReply::Busy, 1, 2),
        StepOutcome::Quiet
    );
    record(&mut state, StepReply::Pending, 1, 4);
    assert_eq!(
        record(&mut state, StepReply::Busy, 1, 4),
        StepOutcome::FirstBusy,
        "progress resets the streak"
    );
}

#[test]
fn walk_state_failures_pause_for_retry_and_report_only_the_first() {
    let mut state = WalkState::default();
    assert_eq!(
        record(&mut state, StepReply::Failed, 1, 0),
        StepOutcome::FirstFailure
    );
    assert!(!state.due(1, at(4)));
    assert!(state.due(1, at(5)));
    assert_eq!(
        record(&mut state, StepReply::Failed, 1, 5),
        StepOutcome::Quiet
    );
    record(&mut state, StepReply::Pending, 1, 10);
    assert_eq!(
        record(&mut state, StepReply::Failed, 1, 10),
        StepOutcome::FirstFailure,
        "a success resets the streak"
    );
}

#[test]
fn walk_state_steps_before_a_failure_still_end_the_walk() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Pending, 1, 0);
    record(&mut state, StepReply::Failed, 1, 0);
    assert_eq!(
        record(&mut state, StepReply::Done, 1, 5),
        StepOutcome::Ended(1)
    );
}

#[test]
fn walk_state_pause_near_the_end_of_time_saturates() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Busy, 1, 0);
    let end = Duration::MAX;
    state.record(StepReply::Busy, 1, end, BUSY, RETRY);
    assert!(state.due(1, end));
}

#[test]
fn walk_status_runs_until_done_for_the_last_request() {
    let mut state = WalkState::default();
    assert_eq!(state.status(0), WalkStatus::Running, "resuming at boot");
    record(&mut state, StepReply::Pending, 1, 0);
    assert_eq!(state.status(1), WalkStatus::Running);
    record(&mut state, StepReply::Done, 1, 1);
    assert_eq!(state.status(1), WalkStatus::Idle);
    assert_eq!(state.status(2), WalkStatus::Running, "a new request");
}

#[test]
fn walk_status_busy_still_runs() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Busy, 1, 0);
    assert_eq!(state.status(1), WalkStatus::Running);
}

#[test]
fn walk_status_fails_until_a_step_succeeds() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Failed, 1, 0);
    assert_eq!(state.status(1), WalkStatus::Failing);
    record(&mut state, StepReply::Pending, 1, 5);
    assert_eq!(state.status(1), WalkStatus::Running);
}

#[test]
fn walk_status_new_request_after_a_failure_runs() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Failed, 1, 0);
    assert_eq!(state.status(2), WalkStatus::Running);
    record(&mut state, StepReply::Failed, 2, 1);
    assert_eq!(state.status(2), WalkStatus::Failing);
}

#[test]
fn walk_status_busy_after_a_failure_runs() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Failed, 1, 0);
    record(&mut state, StepReply::Busy, 1, 5);
    assert_eq!(state.status(1), WalkStatus::Running);
}

#[test]
fn walk_status_done_after_a_failure_idles() {
    let mut state = WalkState::default();
    record(&mut state, StepReply::Failed, 1, 0);
    record(&mut state, StepReply::Done, 1, 5);
    assert_eq!(state.status(1), WalkStatus::Idle);
}

#[test]
fn walk_status_round_trips_through_a_byte() {
    for status in [WalkStatus::Idle, WalkStatus::Running, WalkStatus::Failing] {
        assert_eq!(WalkStatus::from_u8(status.to_u8()), Some(status));
    }
    assert_eq!(WalkStatus::from_u8(3), None);
    assert_eq!(WalkStatus::default().to_u8(), 0);
}
