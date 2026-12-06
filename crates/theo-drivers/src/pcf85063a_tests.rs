use embedded_hal_async::i2c::ErrorKind;
use speculoos::prelude::*;

use crate::{
    datetime::DateTime,
    pcf85063a::{ADDRESS, Alarm, Error, Pcf85063a},
    test_support::{FakePcf85063a, block_on},
};

/// The datasheet address, written independently of [`ADDRESS`].
const DATASHEET_ADDRESS: u8 = 0x51;
const CONTROL_1: usize = 0x00;
const CONTROL_2: usize = 0x01;
const STOP: u8 = 0x20;
const TWELVE_HOUR: u8 = 0x02;
const AIE: u8 = 0x80;
const AF: u8 = 0x40;
const TF: u8 = 0x08;

fn fake() -> FakePcf85063a {
    FakePcf85063a::new(DATASHEET_ADDRESS)
}

fn rtc(fake: FakePcf85063a) -> Pcf85063a<FakePcf85063a> {
    Pcf85063a::new(fake)
}

/// 2026-12-05 21:17:01 UTC, a Saturday.
fn saturday() -> DateTime {
    DateTime::new(2026, 12, 5, 21, 17, 1).expect("valid date")
}

#[test]
fn address_is_datasheet_address() {
    assert_that!(ADDRESS).is_equal_to(DATASHEET_ADDRESS);
}

#[test]
fn time_fresh_chip_with_oscillator_stop_flag_returns_none() {
    let mut rtc = rtc(fake());

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Ok(None));
}

#[test]
fn time_oscillator_stopped_ignores_garbage_registers() {
    let mut fake = fake();
    // OS set; seconds 0x7A and month 0x1F are not valid, 12-hour mode on.
    fake.registers[CONTROL_1] = TWELVE_HOUR;
    fake.registers[0x04..=0x0A].copy_from_slice(&[0xFA, 0x7F, 0x3F, 0x3F, 0x07, 0x1F, 0xFF]);
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Ok(None));
}

#[test]
fn time_stopped_clock_returns_none() {
    let mut fake = fake();
    fake.registers[CONTROL_1] = STOP;
    fake.registers[0x04..=0x0A].copy_from_slice(&[0x01, 0x17, 0x21, 0x05, 0x06, 0x12, 0x26]);
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Ok(None));
}

#[test]
fn time_running_clock_decodes_bcd_registers() {
    let mut fake = fake();
    fake.registers[0x04..=0x0A].copy_from_slice(&[0x59, 0x34, 0x23, 0x31, 0x03, 0x12, 0x99]);
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Ok(DateTime::new(2099, 12, 31, 23, 34, 59)));
}

#[test]
fn time_ignores_unused_high_bits() {
    let mut fake = fake();
    // Bit 7 of minutes, bits 7:6 of hours and days, 7:3 of weekdays and 7:5
    // of months are unused and may read back as anything.
    fake.registers[0x04..=0x0A].copy_from_slice(&[0x00, 0x80, 0xC0, 0xC1, 0xF8, 0xE1, 0x00]);
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Ok(DateTime::new(2000, 1, 1, 0, 0, 0)));
}

#[test]
fn time_reads_all_registers_in_one_transaction_without_writing() {
    let mut fake = fake();
    fake.registers[0x04..=0x0A].copy_from_slice(&[0x01, 0x17, 0x21, 0x05, 0x06, 0x12, 0x26]);
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Ok(Some(saturday())));
    let fake = rtc.release();
    assert_that!(fake.transactions).is_equal_to(1);
    assert_that!(fake.writes).is_empty();
}

#[test]
fn time_invalid_bcd_returns_invalid_time() {
    let mut fake = fake();
    // Seconds 0x5A is not BCD.
    fake.registers[0x04..=0x0A].copy_from_slice(&[0x5A, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00]);
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Err(Error::InvalidTime));
}

#[test]
fn time_impossible_date_returns_invalid_time() {
    let mut fake = fake();
    // 31 February.
    fake.registers[0x04..=0x0A].copy_from_slice(&[0x00, 0x00, 0x00, 0x31, 0x00, 0x02, 0x26]);
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Err(Error::InvalidTime));
}

#[test]
fn time_twelve_hour_mode_returns_invalid_time() {
    let mut fake = fake();
    fake.registers[CONTROL_1] = TWELVE_HOUR;
    fake.registers[0x04..=0x0A].copy_from_slice(&[0x00, 0x00, 0x01, 0x01, 0x00, 0x01, 0x26]);
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Err(Error::InvalidTime));
}

#[test]
fn time_failed_read_returns_bus_error() {
    let mut fake = fake();
    fake.failing = true;
    let mut rtc = rtc(fake);

    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
}

#[test]
fn set_time_stops_clock_writes_bcd_burst_and_restarts() {
    let mut rtc = rtc(fake());

    let result = block_on(rtc.set_time(saturday()));

    assert_that!(result).is_ok();
    // STOP, one burst from 04h (OS clear, Saturday is weekday 6), restart.
    assert_that!(rtc.release().writes).is_equal_to(vec![
        (0x00, vec![STOP]),
        (0x04, vec![0x01, 0x17, 0x21, 0x05, 0x06, 0x12, 0x26]),
        (0x00, vec![0x00]),
    ]);
}

#[test]
fn set_time_repairs_twelve_hour_mode_and_stop_keeping_other_bits() {
    let mut fake = fake();
    // 12-hour mode, STOP, CIE and CAP_SEL.
    fake.registers[CONTROL_1] = TWELVE_HOUR | STOP | 0x04 | 0x01;
    let mut rtc = rtc(fake);

    block_on(rtc.set_time(saturday())).expect("set");
    let time = block_on(rtc.time());

    assert_that!(time).is_equal_to(Ok(Some(saturday())));
    let fake = rtc.release();
    assert_that!(fake.registers[CONTROL_1]).is_equal_to(0x04 | 0x01);
    assert_that!(fake.writes[0]).is_equal_to((0x00, vec![STOP | 0x04 | 0x01]));
}

#[test]
fn set_time_then_time_round_trips_across_the_century() {
    for time in [
        DateTime::new(2000, 1, 1, 0, 0, 0),
        Some(saturday()),
        DateTime::new(2099, 12, 31, 23, 59, 59),
    ] {
        let time = time.expect("valid date");
        let mut rtc = rtc(fake());

        block_on(rtc.set_time(time)).expect("set");

        assert_that!(block_on(rtc.time())).is_equal_to(Ok(Some(time)));
    }
}

#[test]
fn set_time_failed_write_returns_bus_error() {
    let mut fake = fake();
    fake.failing = true;
    let mut rtc = rtc(fake);

    let result = block_on(rtc.set_time(saturday()));

    assert_that!(result).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
}

#[test]
fn set_time_interrupted_after_stop_reads_as_no_time() {
    let mut fake = fake();
    fake.registers[0x04..=0x0A].copy_from_slice(&[0x01, 0x17, 0x21, 0x05, 0x06, 0x12, 0x26]);
    // Control_1 read and STOP write succeed, the time burst fails.
    fake.fail_from = Some(2);
    let mut rtc = rtc(fake);

    let result = block_on(rtc.set_time(saturday()));

    assert_that!(result).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
    let mut fake = rtc.release();
    fake.fail_from = None;
    let mut retried = Pcf85063a::new(fake);
    assert_that!(block_on(retried.time())).is_equal_to(Ok(None));
}

#[test]
fn set_alarm_disarms_then_writes_fields_then_arms() {
    let mut fake = fake();
    fake.registers[CONTROL_2] = AIE | AF | TF;
    let mut rtc = rtc(fake);

    let result = block_on(rtc.set_alarm(Alarm::at(5, 21, 30, 0)));

    assert_that!(result).is_ok();
    let fake = rtc.release();
    // AIE and AF cleared first (TF written as 1 so it stays); second,
    // minute, hour, day enabled (AEN_x clear), weekday disabled; then AIE
    // set with AF written as 1 so an alarm matching meanwhile is kept.
    assert_that!(fake.writes).is_equal_to(vec![
        (0x01, vec![TF]),
        (0x0B, vec![0x00, 0x30, 0x21, 0x05, 0x80]),
        (0x01, vec![AIE | AF | TF]),
    ]);
    assert_that!(fake.registers[CONTROL_2]).is_equal_to(AIE | TF);
}

#[test]
fn set_alarm_encodes_maximum_field_values() {
    let mut rtc = rtc(fake());
    let alarm = Alarm {
        weekday: Some(6),
        ..Alarm::at(31, 23, 59, 59)
    };

    block_on(rtc.set_alarm(alarm)).expect("set");

    assert_that!(rtc.release().writes[1]).is_equal_to((0x0B, vec![0x59, 0x59, 0x23, 0x31, 0x06]));
}

#[test]
fn set_alarm_keeps_other_control_2_bits() {
    let mut fake = fake();
    // MI, HMI and a CLKOUT frequency.
    fake.registers[CONTROL_2] = 0x20 | 0x10 | 0x07;
    let mut rtc = rtc(fake);

    block_on(rtc.set_alarm(Alarm::at(1, 0, 0, 0))).expect("set");

    assert_that!(rtc.release().registers[CONTROL_2]).is_equal_to(AIE | 0x37);
}

#[test]
fn set_alarm_does_not_clear_timer_flag() {
    let mut fake = fake();
    fake.registers[CONTROL_2] = TF;
    let mut rtc = rtc(fake);

    block_on(rtc.set_alarm(Alarm::at(1, 0, 0, 0))).expect("set");

    assert_that!(rtc.release().registers[CONTROL_2] & TF).is_equal_to(TF);
}

#[test]
fn set_alarm_out_of_range_field_returns_invalid_alarm_without_writing() {
    let mut rtc = rtc(fake());
    let alarms = [
        Alarm {
            second: Some(60),
            ..Alarm::DISABLED
        },
        Alarm {
            minute: Some(60),
            ..Alarm::DISABLED
        },
        Alarm {
            hour: Some(24),
            ..Alarm::DISABLED
        },
        Alarm {
            day: Some(0),
            ..Alarm::DISABLED
        },
        Alarm {
            day: Some(32),
            ..Alarm::DISABLED
        },
        Alarm {
            weekday: Some(7),
            ..Alarm::DISABLED
        },
    ];

    for alarm in alarms {
        let result = block_on(rtc.set_alarm(alarm));

        assert_that!(result).is_equal_to(Err(Error::InvalidAlarm));
    }
    assert_that!(rtc.release().writes).is_empty();
}

#[test]
fn set_alarm_disabled_clears_interrupt_and_flag() {
    let mut fake = fake();
    fake.registers[CONTROL_2] = AIE | AF;
    fake.registers[0x0B..=0x0F].copy_from_slice(&[0x00, 0x30, 0x21, 0x05, 0x80]);
    let mut rtc = rtc(fake);

    let result = block_on(rtc.disable_alarm());

    assert_that!(result).is_ok();
    let fake = rtc.release();
    assert_that!(fake.registers[0x0B..=0x0F].to_vec()).is_equal_to(vec![0x80; 5]);
    assert_that!(fake.registers[CONTROL_2]).is_equal_to(0);
}

#[test]
fn set_alarm_failed_bus_returns_bus_error() {
    let mut fake = fake();
    fake.failing = true;
    let mut rtc = rtc(fake);

    let result = block_on(rtc.set_alarm(Alarm::at(1, 0, 0, 0)));

    assert_that!(result).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
}

#[test]
fn set_alarm_failed_field_write_leaves_interrupt_disarmed() {
    let mut fake = fake();
    fake.registers[CONTROL_2] = AIE | AF;
    // Control_2 read and disarm succeed, the alarm burst fails.
    fake.fail_from = Some(2);
    let mut rtc = rtc(fake);

    let result = block_on(rtc.set_alarm(Alarm::at(1, 0, 0, 0)));

    assert_that!(result).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
    assert_that!(rtc.release().registers[CONTROL_2]).is_equal_to(0);
}

#[test]
fn alarm_reads_enabled_fields_back() {
    let mut rtc = rtc(fake());
    let alarm = Alarm {
        weekday: Some(3),
        ..Alarm::at(5, 21, 30, 15)
    };

    block_on(rtc.set_alarm(alarm)).expect("set");
    let read = block_on(rtc.alarm());

    assert_that!(read).is_equal_to(Ok(alarm));
}

#[test]
fn alarm_fresh_chip_returns_disabled() {
    let mut rtc = rtc(fake());

    let read = block_on(rtc.alarm());

    assert_that!(read).is_equal_to(Ok(Alarm::DISABLED));
}

#[test]
fn alarm_disabled_field_ignores_low_bits() {
    let mut fake = fake();
    fake.registers[0x0B..=0x0F].copy_from_slice(&[0x8A, 0xFF, 0x80, 0x80, 0x80]);
    let mut rtc = rtc(fake);

    let read = block_on(rtc.alarm());

    assert_that!(read).is_equal_to(Ok(Alarm::DISABLED));
}

#[test]
fn alarm_ignores_unused_bits() {
    let mut fake = fake();
    // Bit 6 of hour and day, bits 6:3 of weekday are unused.
    fake.registers[0x0B..=0x0F].copy_from_slice(&[0x15, 0x30, 0x61, 0x45, 0x7B]);
    let mut rtc = rtc(fake);

    let read = block_on(rtc.alarm());

    assert_that!(read).is_equal_to(Ok(Alarm {
        weekday: Some(3),
        ..Alarm::at(5, 21, 30, 15)
    }));
}

#[test]
fn alarm_out_of_range_or_invalid_bcd_returns_invalid_alarm() {
    // Register offset from 0Bh and a value that is not a valid field.
    let cases = [
        (1, 0x0A),
        (0, 0x60),
        (1, 0x60),
        (2, 0x24),
        (3, 0x00),
        (3, 0x32),
        (4, 0x07),
    ];

    for (offset, value) in cases {
        let mut fake = fake();
        fake.registers[0x0B + offset] = value;
        let mut rtc = rtc(fake);

        let read = block_on(rtc.alarm());

        assert_that!(read).is_equal_to(Err(Error::InvalidAlarm));
    }
}

#[test]
fn alarm_fired_with_alarm_flag_returns_true() {
    let mut fake = fake();
    fake.registers[CONTROL_2] = AIE | AF;
    let mut rtc = rtc(fake);

    assert_that!(block_on(rtc.alarm_fired())).is_equal_to(Ok(true));
}

#[test]
fn alarm_fired_without_alarm_flag_returns_false() {
    let mut fake = fake();
    fake.registers[CONTROL_2] = AIE | TF;
    let mut rtc = rtc(fake);

    assert_that!(block_on(rtc.alarm_fired())).is_equal_to(Ok(false));
}

#[test]
fn clear_alarm_flag_clears_only_alarm_flag() {
    let mut fake = fake();
    fake.registers[CONTROL_2] = AIE | AF | TF | 0x05;
    let mut rtc = rtc(fake);

    let result = block_on(rtc.clear_alarm_flag());

    assert_that!(result).is_ok();
    let fake = rtc.release();
    assert_that!(fake.writes).is_equal_to(vec![(0x01, vec![AIE | TF | 0x05])]);
    assert_that!(fake.registers[CONTROL_2]).is_equal_to(AIE | TF | 0x05);
}

#[test]
fn clear_alarm_flag_failed_bus_returns_bus_error() {
    let mut fake = fake();
    fake.failing = true;
    let mut rtc = rtc(fake);

    let result = block_on(rtc.clear_alarm_flag());

    assert_that!(result).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
}
