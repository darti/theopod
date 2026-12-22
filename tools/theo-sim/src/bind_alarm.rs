//! Maps the fake alarm onto the alarm members of the `Pod` global (t-232).

use std::cell::RefCell;
use std::rc::Rc;

use slint::{Model, ModelRc, SharedString, VecModel};
use theo_alarm::Ring;
use theo_alarm::{AlarmTime, LocalTime, Periodicity, Week, WeekId, Weekday};
use theo_sim::backend as fake;

use crate::bind::{download_state, sync};
use crate::{AlarmDay, AlarmPeriodicity, AlarmRing, AlarmWeek, Pod, WakeEpisode};

/// An alarm request raised by the UI through a `Pod` callback.
// No `Eq`: the Slint enums only derive `PartialEq`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlarmIntent {
    /// `alarm-set-day-time(week, day, minute)`.
    SetDayTime(AlarmWeek, i32, i32),
    /// `alarm-toggle-day(week, day)`.
    ToggleDay(AlarmWeek, i32),
    /// `alarm-copy-to-school-days(week, day)`.
    CopyToSchoolDays(AlarmWeek, i32),
    /// `alarm-set-periodicity(periodicity, week of today)`.
    SetPeriodicity(AlarmPeriodicity, AlarmWeek),
    /// `alarm-toggle()`.
    Toggle,
    /// `alarm-stop()`.
    Stop,
    /// `alarm-snooze()`.
    Snooze,
    /// `wake-add(id)`.
    WakeAdd(i32),
    /// `wake-remove(id)`.
    WakeRemove(i32),
    /// `wake-move(id, index)`.
    WakeMove(i32, i32),
}

fn week_id(week: AlarmWeek) -> WeekId {
    match week {
        AlarmWeek::A => WeekId::A,
        AlarmWeek::B => WeekId::B,
    }
}

fn weekday(day: i32) -> Option<Weekday> {
    Weekday::from_index(usize::try_from(day).ok()?)
}

fn alarm_time(minute: i32) -> Option<AlarmTime> {
    AlarmTime::new(u16::try_from(minute).ok()?)
}

/// Applies an alarm intent; invalid days, minutes and ids are ignored.
pub fn apply(backend: &mut fake::Backend, intent: AlarmIntent) {
    match intent {
        AlarmIntent::SetDayTime(week, day, minute) => {
            if let (Some(day), Some(time)) = (weekday(day), alarm_time(minute)) {
                backend.alarm_set_day_time(week_id(week), day, time);
            }
        }
        AlarmIntent::ToggleDay(week, day) => {
            if let Some(day) = weekday(day) {
                backend.alarm_toggle_day(week_id(week), day);
            }
        }
        AlarmIntent::CopyToSchoolDays(week, day) => {
            if let Some(day) = weekday(day) {
                backend.alarm_copy_to_school_days(week_id(week), day);
            }
        }
        AlarmIntent::SetPeriodicity(periodicity, current) => {
            let periodicity = match periodicity {
                AlarmPeriodicity::EveryWeek => Periodicity::EveryWeek,
                AlarmPeriodicity::EveryOtherWeek => {
                    Periodicity::every_other_week(backend.now(), week_id(current))
                }
            };
            backend.alarm_set_periodicity(periodicity);
        }
        AlarmIntent::Toggle => backend.alarm_toggle(),
        AlarmIntent::Stop => backend.alarm_stop(),
        AlarmIntent::Snooze => backend.alarm_snooze(),
        AlarmIntent::WakeAdd(id) => {
            if let Ok(id) = u32::try_from(id) {
                backend.wake_add(id);
            }
        }
        AlarmIntent::WakeRemove(id) => {
            if let Ok(id) = u32::try_from(id) {
                backend.wake_remove(id);
            }
        }
        AlarmIntent::WakeMove(id, index) => {
            if let Ok(id) = u32::try_from(id) {
                // A negative index clamps to the start.
                backend.wake_move(id, usize::try_from(index).unwrap_or(0));
            }
        }
    }
}

/// Builds the 7 rows of a week, Monday first.
#[must_use]
pub fn day_rows(week: &Week) -> Vec<AlarmDay> {
    week.days()
        .iter()
        .map(|day| AlarmDay {
            enabled: day.enabled,
            minute: i32::from(day.time.minute()),
        })
        .collect()
}

/// Builds the Wake playlist rows with their show and download, marking the
/// one the next ring plays.
#[must_use]
pub fn wake_rows(backend: &fake::Backend) -> Vec<WakeEpisode> {
    let next = backend.wake_next();
    let shows = backend.shows();
    backend
        .wake_playlist()
        .into_iter()
        .map(|e| {
            let (download, download_percent) = download_state(&e.download, backend.lined_up(e.id));
            let show = shows.iter().find(|s| s.id == e.show_id);
            WakeEpisode {
                id: i32::try_from(e.id).unwrap_or(i32::MAX),
                title: e.title.as_str().into(),
                show_title: show.map_or_else(SharedString::new, |s| s.title.as_str().into()),
                played: e.played,
                download,
                download_percent,
                next: next == Some(e.id),
            }
        })
        .collect()
}

/// Splits the next ring into (day 0..=6, minute), or (-1, -1) for none.
#[must_use]
pub fn next_fields(next: Option<LocalTime>) -> (i32, i32) {
    next.map_or((-1, -1), |at| {
        // `index()` is 0..=6.
        let day = i32::try_from(at.weekday().index()).unwrap_or(-1);
        (day, i32::from(at.minute_of_day()))
    })
}

/// Maps the ring state to the contract's.
#[must_use]
pub fn ring_state(ring: Ring) -> AlarmRing {
    match ring {
        Ring::Idle => AlarmRing::Idle,
        Ring::Ringing { .. } => AlarmRing::Ringing,
        Ring::Snoozed { .. } => AlarmRing::Snoozed,
    }
}

/// Short weekday name for the control window.
fn day_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Mon",
        Weekday::Tuesday => "Tue",
        Weekday::Wednesday => "Wed",
        Weekday::Thursday => "Thu",
        Weekday::Friday => "Fri",
        Weekday::Saturday => "Sat",
        Weekday::Sunday => "Sun",
    }
}

/// Alarm line of the control window: clock, week, ring state, next ring.
#[must_use]
pub fn summary(backend: &fake::Backend) -> String {
    let now = backend.now();
    let second = now.seconds().rem_euclid(60);
    let minute = now.minute_of_day();
    let week = match backend.alarm().clock().schedule().week_of(now) {
        WeekId::A => "A",
        WeekId::B => "B",
    };
    let ring = match backend.alarm().clock().state() {
        Ring::Idle => "",
        Ring::Ringing { .. } => " RINGING",
        Ring::Snoozed { .. } => " snoozed",
    };
    let none = if backend.clock_synced() {
        "off"
    } else {
        "waits for the time"
    };
    let next = backend.alarm_next().map_or_else(
        || none.to_owned(),
        |at| {
            let m = at.minute_of_day();
            format!("{} {:02}:{:02}", day_name(at.weekday()), m / 60, m % 60)
        },
    );
    format!(
        "{} {:02}:{:02}:{second:02} (week {week}){ring} | alarm {next}",
        day_name(now.weekday()),
        minute / 60,
        minute % 60,
    )
}

/// The three alarm models bound to the `Pod` global, installed once.
pub struct AlarmModels {
    week_a: Rc<VecModel<AlarmDay>>,
    week_b: Rc<VecModel<AlarmDay>>,
    wake: Rc<VecModel<WakeEpisode>>,
}

// By hand: Slint's `VecModel` has no `Debug`; row counts are what matters.
impl std::fmt::Debug for AlarmModels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlarmModels")
            .field("wake", &self.wake.row_count())
            .finish_non_exhaustive()
    }
}

impl AlarmModels {
    /// Creates the models and hands them to `pod`.
    #[must_use]
    pub fn install(pod: &Pod<'_>) -> Self {
        let models = Self {
            week_a: Rc::new(VecModel::default()),
            week_b: Rc::new(VecModel::default()),
            wake: Rc::new(VecModel::default()),
        };
        pod.set_alarm_week_a(ModelRc::from(models.week_a.clone()));
        pod.set_alarm_week_b(ModelRc::from(models.week_b.clone()));
        pod.set_wake_playlist(ModelRc::from(models.wake.clone()));
        models
    }
}

/// Writes the alarm state into the `Pod` global.
pub fn push(backend: &fake::Backend, models: &AlarmModels, pod: &Pod<'_>) {
    let alarm = backend.alarm();
    let schedule = alarm.clock().schedule();
    pod.set_alarm_enabled(schedule.enabled);
    pod.set_alarm_periodicity(match schedule.periodicity {
        Periodicity::EveryWeek => AlarmPeriodicity::EveryWeek,
        Periodicity::EveryOtherWeek { .. } => AlarmPeriodicity::EveryOtherWeek,
    });
    pod.set_alarm_current_week(match schedule.week_of(backend.now()) {
        WeekId::A => AlarmWeek::A,
        WeekId::B => AlarmWeek::B,
    });
    let (day, minute) = next_fields(backend.alarm_next());
    pod.set_alarm_next_day(day);
    pod.set_alarm_next_minute(minute);
    pod.set_alarm_ring(ring_state(alarm.clock().state()));
    pod.set_alarm_low_battery_risk(backend.alarm_low_battery_risk());
    // A week always has 7 rows: the row index is its id.
    sync(&models.week_a, day_rows(&schedule.week_a), |_| 0);
    sync(&models.week_b, day_rows(&schedule.week_b), |_| 0);
    sync(&models.wake, wake_rows(backend), |row| row.id);
}

/// Registers every alarm callback; the next tick pushes the result.
pub fn connect(backend: &Rc<RefCell<fake::Backend>>, pod: &Pod<'_>) {
    let call = |backend: &Rc<RefCell<fake::Backend>>| {
        let backend = backend.clone();
        move |intent: AlarmIntent| apply(&mut backend.borrow_mut(), intent)
    };
    let apply_intent = call(backend);
    pod.on_alarm_set_day_time(move |week, day, minute| {
        apply_intent(AlarmIntent::SetDayTime(week, day, minute));
    });
    let apply_intent = call(backend);
    pod.on_alarm_toggle_day(move |week, day| apply_intent(AlarmIntent::ToggleDay(week, day)));
    let apply_intent = call(backend);
    pod.on_alarm_copy_to_school_days(move |week, day| {
        apply_intent(AlarmIntent::CopyToSchoolDays(week, day));
    });
    let apply_intent = call(backend);
    pod.on_alarm_set_periodicity(move |periodicity, current| {
        apply_intent(AlarmIntent::SetPeriodicity(periodicity, current));
    });
    let apply_intent = call(backend);
    pod.on_alarm_toggle(move || apply_intent(AlarmIntent::Toggle));
    let apply_intent = call(backend);
    pod.on_alarm_stop(move || apply_intent(AlarmIntent::Stop));
    let apply_intent = call(backend);
    pod.on_alarm_snooze(move || apply_intent(AlarmIntent::Snooze));
    let apply_intent = call(backend);
    pod.on_wake_add(move |id| apply_intent(AlarmIntent::WakeAdd(id)));
    let apply_intent = call(backend);
    pod.on_wake_remove(move |id| apply_intent(AlarmIntent::WakeRemove(id)));
    let apply_intent = call(backend);
    pod.on_wake_move(move |id, index| apply_intent(AlarmIntent::WakeMove(id, index)));
}

#[cfg(test)]
#[path = "bind_alarm_tests.rs"]
mod bind_alarm_tests;
