//! "Copier sur les jours d'école" of the day editor (t-339, mockup 08): it
//! asks `Pod` to copy the day to Monday-Friday of its week, then confirms
//! with a 2 s banner.

use super::*;

impl Ui {
    /// Records `alarm-copy-to-school-days` like the other calls.
    fn record_copies(&self) {
        let log = self.calls.clone();
        self.window
            .global::<Pod>()
            .on_alarm_copy_to_school_days(move |week, day| {
                log.borrow_mut()
                    .push(format!("alarm-copy-to-school-days {week:?} {day}"));
            });
    }

    /// The day editor of `day`, from Réveil's tiles.
    fn open_day(&self, day: usize) {
        self.record_copies();
        self.open_alarm();
        self.tap_id("AlarmOverview::tile", day);
    }

    fn copied_banners(&self) -> usize {
        ElementHandle::find_by_element_id(&self.window, "AlarmDayEditor::copied-banner").count()
    }
}

#[test]
fn ui_copy_tap_copies_the_day_in_portrait() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_day(1);
    ui.tap_id("AlarmDayEditor::copy", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-copy-to-school-days A 1".to_owned()]);
}

#[test]
fn ui_copy_tap_copies_a_weekend_day_in_landscape() {
    let ui = alarm_ui(LANDSCAPE, 1);
    ui.open_day(5);
    ui.tap_id("AlarmDayEditor::copy-wide", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-copy-to-school-days A 5".to_owned()]);
}

#[test]
fn ui_copy_works_on_a_disabled_day() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_day(6); // Sunday, off.
    ui.tap_id("AlarmDayEditor::copy", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-copy-to-school-days A 6".to_owned()]);
}

#[test]
fn ui_copy_copies_in_the_week_shown() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.window
        .global::<Pod>()
        .set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    ui.record_copies();
    ui.open_alarm();
    ui.tap_id("AlarmOverview::tab-b", 0);
    ui.tap_id("AlarmOverview::tile", 2);
    ui.tap_id("AlarmDayEditor::copy", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-copy-to-school-days B 2".to_owned()]);
}

#[test]
fn ui_copy_banner_shows_for_two_seconds() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_day(1);
    let before = ui.copied_banners();
    ui.tap_id("AlarmDayEditor::copy", 0);
    let shown = ui.copied_banners();
    mock_elapsed_time(Duration::from_millis(1_900));
    let still = ui.copied_banners();
    mock_elapsed_time(Duration::from_millis(200));

    assert_that!((before, shown, still)).is_equal_to((0, 1, 1));
    assert_that!(ui.copied_banners()).is_equal_to(0);
}

#[test]
fn ui_copy_banner_names_the_week_only_when_they_alternate() {
    let ui = alarm_ui(PORTRAIT, 1);
    let weeks = ui.window.global::<AlarmWeeks>();
    let every = weeks.invoke_copied(AlarmWeek::A);
    ui.window
        .global::<Pod>()
        .set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);

    assert_that!(every.as_str()).is_equal_to("Copié sur lun–ven");
    assert_that!(weeks.invoke_copied(AlarmWeek::A).as_str())
        .is_equal_to("Copié sur lun–ven (sem. A)");
    assert_that!(weeks.invoke_copied(AlarmWeek::B).as_str())
        .is_equal_to("Copié sur lun–ven (sem. B)");
}

#[test]
fn ui_copy_banner_is_gone_on_reopening() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_day(1);
    ui.tap_id("AlarmDayEditor::copy", 0);
    let shown = ui.copied_banners();
    ui.pwr();
    ui.tap_id("AlarmOverview::tile", 2);

    assert_that!((shown, ui.copied_banners())).is_equal_to((1, 0));
}

#[test]
fn ui_copy_again_restarts_the_two_seconds() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_day(1);
    ui.tap_id("AlarmDayEditor::copy", 0);
    mock_elapsed_time(Duration::from_millis(1_500));
    ui.tap_id("AlarmDayEditor::copy", 0);
    mock_elapsed_time(Duration::from_millis(1_900));
    let still = ui.copied_banners();
    mock_elapsed_time(Duration::from_millis(200));

    assert_that!((still, ui.copied_banners())).is_equal_to((1, 0));
}

// Regression (t-339): the banner covers the top steppers; a tap on it
// stepped the hidden time after the copy, so Monday-Friday no longer
// matched the time shown.
#[test]
fn ui_copy_banner_takes_the_covered_steppers_taps() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_day(1);
    ui.tap_id("AlarmDayEditor::copy", 0);
    ui.calls.borrow_mut().clear();
    let banner = ui.element("AlarmDayEditor::copied-banner", 0);
    let plus = ui.element("TimeColumn::plus", 0);
    let top = banner.absolute_position().y.max(plus.absolute_position().y);
    let bottom = (banner.absolute_position().y + banner.size().height)
        .min(plus.absolute_position().y + plus.size().height);
    let (x, _) = ui.centre("TimeColumn::plus", 0);
    ui.tap(x, (top + bottom) / 2.0);

    assert_that!(top).is_less_than(bottom);
    assert_that!(ui.calls()).is_empty();
    assert_that!(ui.copied_banners()).is_equal_to(0);
}

#[test]
fn ui_copy_banner_fits_under_the_header_in_landscape() {
    let ui = alarm_ui(LANDSCAPE, 1);
    ui.open_day(5);
    ui.tap_id("AlarmDayEditor::copy-wide", 0);
    let banner = ui.element("AlarmDayEditor::copied-banner", 0);
    let at = banner.absolute_position();
    let size = banner.size();

    assert_that!(at.x).is_greater_than_or_equal_to(0.0);
    assert_that!(at.x + size.width).is_less_than_or_equal_to(LANDSCAPE.width as f32);
    assert_that!(at.y + size.height).is_less_than_or_equal_to(LANDSCAPE.height as f32);
}
