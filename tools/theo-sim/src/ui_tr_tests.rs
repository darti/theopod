//! The `Tr` global (t-415): strings and formats picked by `Pod.language`.

use super::*;
use crate::{Language, Tr};

/// Monday 14 December 2026, in days since 1970-01-01.
const MONDAY: i32 = 20_801;

impl Ui {
    /// Switches the interface language, as the settings owner does.
    pub(super) fn set_language(&self, language: Language) {
        self.window.global::<Pod>().set_language(language);
    }
}

#[test]
fn tr_pick_follows_the_language() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();

    ui.set_language(Language::Fr);
    assert_that!(tr.invoke_pick("Annuler".into(), "Cancel".into()).as_str()).is_equal_to("Annuler");
    ui.set_language(Language::En);
    assert_that!(tr.invoke_pick("Annuler".into(), "Cancel".into()).as_str()).is_equal_to("Cancel");
}

#[test]
fn tr_plural_french_zero_is_singular() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();
    ui.set_language(Language::Fr);
    let form = |n| {
        tr.invoke_plural(
            n,
            "un".into(),
            "plusieurs".into(),
            "one".into(),
            "many".into(),
        )
        .to_string()
    };

    assert_that!(form(0)).is_equal_to("un".to_owned());
    assert_that!(form(1)).is_equal_to("un".to_owned());
    assert_that!(form(2)).is_equal_to("plusieurs".to_owned());
}

#[test]
fn tr_plural_english_zero_is_plural() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();
    ui.set_language(Language::En);
    let form = |n| {
        tr.invoke_plural(
            n,
            "un".into(),
            "plusieurs".into(),
            "one".into(),
            "many".into(),
        )
        .to_string()
    };

    assert_that!(form(0)).is_equal_to("many".to_owned());
    assert_that!(form(1)).is_equal_to("one".to_owned());
    assert_that!(form(2)).is_equal_to("many".to_owned());
}

#[test]
fn tr_time_formats() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();

    ui.set_language(Language::Fr);
    assert_that!(tr.invoke_time(425).as_str()).is_equal_to("7h05");
    assert_that!(tr.invoke_time(0).as_str()).is_equal_to("0h00");
    ui.set_language(Language::En);
    assert_that!(tr.invoke_time(425).as_str()).is_equal_to("7:05");
    assert_that!(tr.invoke_time(0).as_str()).is_equal_to("0:00");
}

#[test]
fn tr_status_clock_formats() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();

    ui.set_language(Language::Fr);
    assert_that!(tr.invoke_status_clock(false, -1).as_str()).is_equal_to("--h--");
    assert_that!(tr.invoke_status_clock(true, 425).as_str()).is_equal_to("7h05");
    assert_that!(tr.invoke_status_clock(true, 1440).as_str()).is_equal_to("");
    ui.set_language(Language::En);
    assert_that!(tr.invoke_status_clock(false, -1).as_str()).is_equal_to("--:--");
    assert_that!(tr.invoke_status_clock(true, 425).as_str()).is_equal_to("7:05");
    assert_that!(tr.invoke_status_clock(true, 1440).as_str()).is_equal_to("");
}

#[test]
fn tr_next_alarm_formats() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();

    ui.set_language(Language::Fr);
    assert_that!(tr.invoke_next_alarm(1, 425).as_str()).is_equal_to("mar 7h05");
    ui.set_language(Language::En);
    assert_that!(tr.invoke_next_alarm(1, 425).as_str()).is_equal_to("Tue 7:05");
}

#[test]
fn tr_date_formats() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();

    ui.set_language(Language::Fr);
    assert_that!(tr.invoke_date(MONDAY + 1).as_str()).is_equal_to("mardi 15 décembre");
    assert_that!(tr.invoke_date(MONDAY + 18).as_str()).is_equal_to("vendredi 1er janvier");
    assert_that!(tr.invoke_date(-1).as_str()).is_equal_to("");
    ui.set_language(Language::En);
    assert_that!(tr.invoke_date(MONDAY + 1).as_str()).is_equal_to("Tuesday 15 December");
    assert_that!(tr.invoke_date(MONDAY + 18).as_str()).is_equal_to("Friday 1 January");
    assert_that!(tr.invoke_date(-1).as_str()).is_equal_to("");
}

#[test]
fn tr_english_names() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();
    ui.set_language(Language::En);

    assert_that!(tr.invoke_weekday_tile(0).as_str()).is_equal_to("MON");
    assert_that!(tr.invoke_weekday_short(6).as_str()).is_equal_to("Sun");
    assert_that!(tr.invoke_weekday_title(0).as_str()).is_equal_to("Monday");
    assert_that!(tr.invoke_month_short(2).as_str()).is_equal_to("Feb");
}

#[test]
fn tr_every_index_is_named() {
    let ui = Ui::new(vec![], &[]);
    let tr = ui.window.global::<Tr>();

    for language in [Language::Fr, Language::En] {
        ui.set_language(language);
        for day in 0..7 {
            let forms = [
                tr.invoke_weekday(day),
                tr.invoke_weekday_short(day),
                tr.invoke_weekday_tile(day),
                tr.invoke_weekday_title(day),
            ];
            for form in forms {
                assert_that!(form.is_empty())
                    .named(&format!("day {day}"))
                    .is_false();
            }
        }
        for month in 1..=12 {
            for form in [tr.invoke_month(month), tr.invoke_month_short(month)] {
                assert_that!(form.is_empty())
                    .named(&format!("month {month}"))
                    .is_false();
            }
        }
    }
}
