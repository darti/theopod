use super::pmic_probe::{
    KEY_QUIET_MS, KeyWatch, KeyWatchAction, ProbeMode, SLEEP_STAGES_S, SleepRecord, measure_sleep,
    next_stage,
};

#[test]
fn probe_mode_parse_unset_is_watch() {
    assert_eq!(ProbeMode::parse(None), Some(ProbeMode::Watch));
}

#[test]
fn probe_mode_parse_names_select_each_mode() {
    assert_eq!(ProbeMode::parse(Some("watch")), Some(ProbeMode::Watch));
    assert_eq!(ProbeMode::parse(Some("set-rtc")), Some(ProbeMode::SetRtc));
    assert_eq!(ProbeMode::parse(Some("sleep")), Some(ProbeMode::Sleep));
}

#[test]
fn probe_mode_parse_unknown_name_is_none() {
    assert_eq!(ProbeMode::parse(Some("sleeps")), None);
    assert_eq!(ProbeMode::parse(Some("")), None);
}

#[test]
fn sleep_record_decode_reads_back_each_encoded_record() {
    for record in [
        SleepRecord::Stage {
            index: 2,
            start: 0x00AB_CDEF,
        },
        SleepRecord::Stop { start: 7 },
        SleepRecord::Done,
    ] {
        assert_eq!(SleepRecord::decode(record.encode()), Some(record));
    }
}

#[test]
fn sleep_record_encode_keeps_low_24_bits_of_start() {
    let record = SleepRecord::Stage {
        index: 0,
        start: 0x1234_5678,
    };
    assert_eq!(
        SleepRecord::decode(record.encode()),
        Some(SleepRecord::Stage {
            index: 0,
            start: 0x0034_5678
        })
    );
}

#[test]
fn sleep_record_decode_foreign_values_are_none() {
    // Zero after a chip reset, the sleep-check tag, an unknown stage.
    assert_eq!(SleepRecord::decode(0), None);
    assert_eq!(SleepRecord::decode(0x5EE9_0001), None);
    let unknown_stage = SleepRecord::Done.encode() & !0x0F00_0000 | 0x0700_0000;
    assert_eq!(SleepRecord::decode(unknown_stage), None);
}

#[test]
fn sleep_record_requested_s_follows_the_stage() {
    let stage = |index| SleepRecord::Stage { index, start: 0 };
    assert_eq!(stage(0).requested_s(), Some(60));
    assert_eq!(stage(1).requested_s(), Some(600));
    assert_eq!(stage(2).requested_s(), Some(3600));
    assert_eq!(SleepRecord::Stop { start: 0 }.requested_s(), Some(60));
    assert_eq!(SleepRecord::Done.requested_s(), None);
}

#[test]
fn next_stage_walks_the_stages_then_ends() {
    assert_eq!(next_stage(0), Some(1));
    assert_eq!(next_stage(1), Some(2));
    assert_eq!(next_stage(2), None);
}

#[test]
fn measure_sleep_late_wake_reports_positive_error() {
    let measure = measure_sleep(600, 1_000, 1_630);
    assert_eq!(measure.elapsed_s, 630);
    assert_eq!(measure.error_s, 30);
    assert!(measure.within_bound);
}

#[test]
fn measure_sleep_early_wake_reports_negative_error() {
    let measure = measure_sleep(60, 1_000, 1_055);
    assert_eq!(measure.error_s, -5);
    assert!(measure.within_bound);
}

#[test]
fn measure_sleep_error_of_half_the_sleep_is_out_of_bound() {
    assert!(!measure_sleep(60, 0, 90).within_bound);
    assert!(!measure_sleep(60, 0, 30).within_bound);
    assert!(measure_sleep(60, 0, 89).within_bound);
}

#[test]
fn measure_sleep_across_the_24_bit_wrap_counts_forward() {
    let measure = measure_sleep(60, 0x00FF_FFF0, 0x0100_002C);
    assert_eq!(measure.elapsed_s, 60);
    assert_eq!(measure.error_s, 0);
}

#[test]
fn key_watch_first_read_is_changed() {
    let mut watch = KeyWatch::default();
    assert_eq!(watch.observe(0, 0, Some(0)), KeyWatchAction::Changed);
}

#[test]
fn key_watch_same_reads_without_key_bits_stay_quiet() {
    let mut watch = KeyWatch::default();
    watch.observe(0, 0, Some(0x10));
    assert_eq!(
        watch.observe(KEY_QUIET_MS * 3, 0, Some(0x10)),
        KeyWatchAction::Quiet
    );
}

#[test]
fn key_watch_status_or_level_change_is_changed() {
    let mut watch = KeyWatch::default();
    watch.observe(0, 0, Some(0));
    assert_eq!(watch.observe(100, 0x08, Some(0)), KeyWatchAction::Changed);
    assert_eq!(
        watch.observe(200, 0x08, Some(0x10)),
        KeyWatchAction::Changed
    );
    assert_eq!(watch.observe(300, 0x08, None), KeyWatchAction::Changed);
}

#[test]
fn key_watch_latched_bits_are_due_for_clearing_after_quiet() {
    let mut watch = KeyWatch::default();
    watch.observe(0, 0x08, Some(0));
    assert_eq!(
        watch.observe(KEY_QUIET_MS - 1, 0x08, Some(0)),
        KeyWatchAction::Quiet
    );
    assert_eq!(
        watch.observe(KEY_QUIET_MS, 0x08, Some(0)),
        KeyWatchAction::ClearDue
    );
}

#[test]
fn key_watch_change_restarts_the_quiet_time() {
    let mut watch = KeyWatch::default();
    watch.observe(0, 0x04, Some(0x10));
    watch.observe(KEY_QUIET_MS - 1, 0x04, Some(0));
    assert_eq!(
        watch.observe(KEY_QUIET_MS, 0x04, Some(0)),
        KeyWatchAction::Quiet
    );
    assert_eq!(
        watch.observe(2 * KEY_QUIET_MS - 1, 0x04, Some(0)),
        KeyWatchAction::ClearDue
    );
}

#[test]
fn key_watch_failed_clear_is_due_again_after_another_quiet() {
    let mut watch = KeyWatch::default();
    watch.observe(0, 0x08, Some(0));
    assert_eq!(
        watch.observe(KEY_QUIET_MS, 0x08, Some(0)),
        KeyWatchAction::ClearDue
    );
    assert_eq!(
        watch.observe(KEY_QUIET_MS + 1, 0x08, Some(0)),
        KeyWatchAction::Quiet
    );
    assert_eq!(
        watch.observe(2 * KEY_QUIET_MS, 0x08, Some(0)),
        KeyWatchAction::ClearDue
    );
}

#[test]
fn key_watch_other_irq_bits_never_fall_due() {
    let mut watch = KeyWatch::default();
    watch.observe(0, 0xF3, Some(0));
    assert_eq!(
        watch.observe(KEY_QUIET_MS * 2, 0xF3, Some(0)),
        KeyWatchAction::Quiet
    );
}

#[test]
fn sleep_record_decode_reads_back_every_stage() {
    for index in 0..SLEEP_STAGES_S.len() as u8 {
        let record = SleepRecord::Stage {
            index,
            start: 0x00FF_FFFF,
        };
        assert_eq!(SleepRecord::decode(record.encode()), Some(record));
    }
}

#[test]
fn sleep_record_decode_stage_past_the_last_is_none() {
    assert_eq!(SleepRecord::decode(0xA300_0000), None);
    assert_eq!(SleepRecord::decode(0xAD00_0000), None);
}

#[test]
fn next_stage_past_the_last_is_none() {
    assert_eq!(next_stage(3), None);
    assert_eq!(next_stage(u8::MAX), None);
}

#[test]
fn measure_sleep_rtc_behind_start_is_out_of_bound() {
    // The RTC reset by a PMIC power-off reads before the start.
    let measure = measure_sleep(60, 1_000, 900);
    assert!(!measure.within_bound);
}

#[test]
fn key_watch_cleared_status_is_a_change() {
    let mut watch = KeyWatch::default();
    watch.observe(0, 0x08, Some(0));
    assert_eq!(
        watch.observe(KEY_QUIET_MS, 0x08, Some(0)),
        KeyWatchAction::ClearDue
    );
    assert_eq!(
        watch.observe(KEY_QUIET_MS + 100, 0x00, Some(0)),
        KeyWatchAction::Changed
    );
}
