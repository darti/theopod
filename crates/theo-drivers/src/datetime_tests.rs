use speculoos::prelude::*;

use crate::datetime::DateTime;

/// 2026-12-05 21:17:01 UTC, a Saturday.
fn saturday() -> DateTime {
    DateTime::new(2026, 12, 5, 21, 17, 1).expect("valid date")
}

#[test]
fn date_time_new_rejects_out_of_range_fields() {
    assert_that!(DateTime::new(1999, 12, 31, 23, 59, 59)).is_none();
    assert_that!(DateTime::new(2100, 1, 1, 0, 0, 0)).is_none();
    assert_that!(DateTime::new(2026, 0, 1, 0, 0, 0)).is_none();
    assert_that!(DateTime::new(2026, 13, 1, 0, 0, 0)).is_none();
    assert_that!(DateTime::new(2026, 1, 0, 0, 0, 0)).is_none();
    assert_that!(DateTime::new(2026, 4, 31, 0, 0, 0)).is_none();
    assert_that!(DateTime::new(2026, 2, 29, 0, 0, 0)).is_none();
    assert_that!(DateTime::new(2026, 1, 1, 24, 0, 0)).is_none();
    assert_that!(DateTime::new(2026, 1, 1, 0, 60, 0)).is_none();
    assert_that!(DateTime::new(2026, 1, 1, 0, 0, 60)).is_none();
}

#[test]
fn date_time_new_accepts_leap_days_and_range_ends() {
    assert_that!(DateTime::new(2028, 2, 29, 0, 0, 0)).is_some();
    // 2000 is a leap year (divisible by 400).
    assert_that!(DateTime::new(2000, 2, 29, 0, 0, 0)).is_some();
    assert_that!(DateTime::new(2000, 1, 1, 0, 0, 0)).is_some();
    assert_that!(DateTime::new(2099, 12, 31, 23, 59, 59)).is_some();
}

#[test]
fn date_time_from_unix_matches_calendar() {
    // `date -u -r 1796505421`: Sat Dec  5 21:17:01 UTC 2026.
    assert_that!(DateTime::from_unix(1_796_505_421)).is_equal_to(Some(saturday()));
    assert_that!(DateTime::from_unix(946_684_800)).is_equal_to(DateTime::new(2000, 1, 1, 0, 0, 0));
    // 2028-02-29 12:00:00.
    assert_that!(DateTime::from_unix(1_835_438_400))
        .is_equal_to(DateTime::new(2028, 2, 29, 12, 0, 0));
    assert_that!(DateTime::from_unix(4_102_444_799))
        .is_equal_to(DateTime::new(2099, 12, 31, 23, 59, 59));
}

#[test]
fn date_time_from_unix_outside_rtc_century_returns_none() {
    assert_that!(DateTime::from_unix(946_684_799)).is_none();
    assert_that!(DateTime::from_unix(0)).is_none();
    // 2100-01-01 00:00:00.
    assert_that!(DateTime::from_unix(4_102_444_800)).is_none();
    assert_that!(DateTime::from_unix(u32::MAX)).is_none();
}

#[test]
fn date_time_every_day_of_the_century_matches_independent_calendar() {
    // Month lengths written out independently of the module's calendar.
    const LENGTHS: [u8; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let (mut year, mut month, mut day) = (2000_u16, 1_u8, 1_u8);
    let mut unix = 946_684_800_u32;
    let mut weekday = 6;
    while year <= 2099 {
        let midday = DateTime::new(year, month, day, 12, 34, 56).expect("valid day");
        let expected_unix = unix + 12 * 3600 + 34 * 60 + 56;

        assert_that!(DateTime::from_unix(expected_unix)).is_equal_to(Some(midday));
        assert_that!(midday.unix()).is_equal_to(expected_unix);
        assert_that!(midday.weekday()).is_equal_to(weekday);

        // Every year of 2000-2099 divisible by 4 is a leap year.
        let leap = year % 4 == 0;
        let length = if month == 2 && leap {
            29
        } else {
            LENGTHS[usize::from(month - 1)]
        };
        day += 1;
        if day > length {
            day = 1;
            month += 1;
            if month > 12 {
                month = 1;
                year += 1;
            }
        }
        unix += 86_400;
        weekday = (weekday + 1) % 7;
    }
    assert_that!(unix).is_equal_to(4_102_444_800);
}

#[test]
fn date_time_weekday_counts_from_sunday() {
    assert_that!(saturday().weekday()).is_equal_to(6);
    // 2026-12-06 is a Sunday.
    assert_that!(DateTime::new(2026, 12, 6, 0, 0, 0).map(DateTime::weekday)).is_equal_to(Some(0));
}

#[test]
fn date_time_year_of_century_counts_from_2000() {
    assert_that!(saturday().year_of_century()).is_equal_to(26);
    assert_that!(DateTime::new(2099, 1, 1, 0, 0, 0).map(DateTime::year_of_century))
        .is_equal_to(Some(99));
}

#[test]
fn date_time_orders_chronologically() {
    let earlier = DateTime::new(2026, 12, 5, 21, 17, 0).expect("valid date");

    assert_that!(earlier < saturday()).is_true();
    assert_that!(DateTime::new(2027, 1, 1, 0, 0, 0) > Some(saturday())).is_true();
}
