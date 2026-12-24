//! Binds the `Pod` global to the podcast runtime and the player (t-270).
//!
//! Same shape as the simulator's `tools/theo-sim/src/bind.rs`: callbacks
//! only record an intent (they never await), and a 250 ms Slint timer
//! pushes the state, which keeps the contract's 4 Hz cap (ADR-0034).
//! MVP: #t-273 alarm members stay at their defaults (no alarm runtime yet).
use alloc::{rc::Rc, vec::Vec};
use core::cell::RefCell;

use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, SharedString, Timer,
    TimerMode, VecModel, Weak, platform::software_renderer::MinimalSoftwareWindow,
};
use theo_audio::PausedSeek;
use theo_podcasts::{
    catalogue::{AudioState, EpisodeId, SubscriptionId},
    cover::{COVER_SIDE, rgb565_to_rgb8},
    listing::{EpisodeRow, PeriodRow, Periods, ShowRow, unplayed_total},
    walk::WalkStatus,
};

use crate::{
    DownloadState, Episode, EraseState, Language, MainWindow, NetworkState, Period, PlaybackState,
    Pod, Show, TextEdit,
    device::{
        battery,
        library::{self, Action, Selection, Snapshot},
        network::{self, Link},
        player::{self, Request},
        set_volume, settings, volume,
    },
    keyboard_ui, search_ui, wifi_ui,
};

/// Push period: at most 4 property changes a second.
const TICK: core::time::Duration = core::time::Duration::from_millis(250);
/// Volume change per `volume-up` / `volume-down`, in percent.
const VOLUME_STEP: u8 = 10;

/// The paused episode: the player stops, the UI keeps showing it.
#[derive(Debug, Clone)]
struct Paused {
    id: EpisodeId,
    show: Option<SubscriptionId>,
    /// Shown position, moved by seeks while paused (t-277, t-313).
    seek: PausedSeek,
}

/// A drill-down as the contract's ids (t-286); -1 none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Selected {
    show: i32,
    year: i32,
    month: i32,
}

impl Selected {
    const NONE: Self = Self {
        show: -1,
        year: -1,
        month: -1,
    };

    /// The catalogue selection; a level without its parent is none.
    fn selection(self) -> Selection {
        let show = u64::try_from(self.show).ok().map(SubscriptionId);
        let year = show.and(u16::try_from(self.year).ok());
        let month = year.and(u8::try_from(self.month).ok());
        Selection { show, year, month }
    }
}

impl Default for Selected {
    fn default() -> Self {
        Self::NONE
    }
}

#[derive(Debug, Default)]
struct State {
    /// What the UI asked to list, with the single year or month a listing
    /// selected for it.
    selected: Selected,
    /// What the UI shows: `selected` as its listing resolved it.
    shown: Selected,
    paused: Option<Paused>,
    /// The title of the episode last asked to play, by id.
    title: Option<(EpisodeId, SharedString)>,
    /// Snapshot generation and selection the models show; `None` before
    /// the first push.
    listed: Option<(u32, Selected)>,
    /// The cover generation the image shows; `None` before the first push.
    cover: Option<u32>,
    /// What the player reported at the previous tick.
    playing: Option<EpisodeId>,
    /// Ids of the `episodes` model rows, in order.
    rows: Vec<i32>,
    /// The row showing a live position, and that position.
    live: Option<(usize, i32)>,
}

/// Keeps the binding alive: dropping it stops the pushes.
pub struct Binding {
    _timer: Timer,
    keys: keyboard_ui::Queue,
    #[cfg(feature = "handwriting")]
    ink: &'static crate::ink_ui::InkBinding,
}

impl Binding {
    /// Dispatches the keyboard's queued keys to `window` (ADR-0056).
    /// With `handwriting`, applies the ink first: its keys are queued there.
    pub fn drain_keys(&self, window: &MinimalSoftwareWindow) {
        #[cfg(feature = "handwriting")]
        self.ink.poll(embassy_time::Instant::now().as_millis());
        self.keys.drain(window);
    }

    /// Paints the handwriting not drawn by Slint yet; returns the rows changed.
    #[cfg(feature = "handwriting")]
    pub fn ink_paint(
        &self,
        frame: &mut [u8],
        panel: theo_ink::overlay::Panel,
        redrawn: &[core::ops::Range<u16>],
    ) -> Option<core::ops::Range<u16>> {
        self.ink.paint(frame, panel, redrawn)
    }

    /// Whether handwriting waits for the end of a character.
    pub fn ink_pending(&self) -> bool {
        #[cfg(feature = "handwriting")]
        return self.ink.is_pending();
        #[cfg(not(feature = "handwriting"))]
        false
    }
}

/// The models bound to the `Pod` list properties.
struct Models {
    shows: Rc<VecModel<Show>>,
    years: Rc<VecModel<Period>>,
    months: Rc<VecModel<Period>>,
    episodes: Rc<VecModel<Episode>>,
}

/// The UI's language for a stored one.
fn ui_language(language: theo_wifi::Language) -> Language {
    match language {
        theo_wifi::Language::Fr => Language::Fr,
        theo_wifi::Language::En => Language::En,
    }
}

/// The stored language for the UI's.
fn stored_language(language: Language) -> theo_wifi::Language {
    match language {
        Language::Fr => theo_wifi::Language::Fr,
        Language::En => theo_wifi::Language::En,
    }
}

/// Connects the callbacks and starts the pushes.
///
/// `language` is the stored one; `None` (first boot) starts in French on
/// the language screen.
pub fn bind(ui: &MainWindow, language: Option<theo_wifi::Language>) -> Binding {
    let pod = ui.global::<Pod>();
    pod.set_language(ui_language(language.unwrap_or(theo_wifi::Language::Fr)));
    pod.set_language_chosen(language.is_some());
    // The screen already shows the choice: only the store follows.
    pod.on_choose_language(|chosen| settings::choose_language(stored_language(chosen)));
    let models = Models {
        shows: Rc::new(VecModel::default()),
        years: Rc::new(VecModel::default()),
        months: Rc::new(VecModel::default()),
        episodes: Rc::new(VecModel::default()),
    };
    pod.set_shows(ModelRc::from(models.shows.clone()));
    pod.set_years(ModelRc::from(models.years.clone()));
    pod.set_months(ModelRc::from(models.months.clone()));
    pod.set_episodes(ModelRc::from(models.episodes.clone()));
    let models = Rc::new(models);
    let state = Rc::new(RefCell::new(State::default()));
    let window = ui.as_weak();
    connect(&pod, &state, &window, &models);
    let wifi = wifi_ui::Screen::new();
    wifi_ui::connect(&pod, &wifi, ui.as_weak());
    wifi_ui::connect_edit(&ui.global::<TextEdit>());
    let search = search_ui::Search::install(&pod);
    search_ui::Search::connect(&search, &pod, ui.as_weak());
    search_ui::connect_edit(&ui.global::<TextEdit>());
    let keys = keyboard_ui::Queue::default();
    keys.connect(&pod);
    #[cfg(feature = "handwriting")]
    let ink = crate::ink_ui::binding();
    #[cfg(feature = "handwriting")]
    ink.connect(ui, &keys);
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, TICK, move || {
        if let Some(ui) = window.upgrade() {
            let pod = ui.global::<Pod>();
            push(&pod, &state, &models);
            wifi_ui::push(&pod, &wifi);
            search.push(&pod);
        }
    });
    Binding {
        _timer: timer,
        keys,
        #[cfg(feature = "handwriting")]
        ink,
    }
}

/// The selection changes: the lists and `selected-*` follow at once,
/// keeping what the last listing has of the new selection.
struct Selector {
    state: Rc<RefCell<State>>,
    window: Weak<MainWindow>,
    models: Rc<Models>,
}

impl Selector {
    /// Lists `change(selected)` from now on, shown as asked until listed.
    fn select(&self, change: impl FnOnce(Selected) -> Selected) {
        let mut state = self.state.borrow_mut();
        let selected = change(state.selected);
        state.selected = selected;
        state.shown = selected;
        library::select(selected.selection());
        if let Some(ui) = self.window.upgrade() {
            list(&ui.global::<Pod>(), &mut state, &self.models);
        }
    }
}

fn connect(
    pod: &Pod<'_>,
    state: &Rc<RefCell<State>>,
    window: &Weak<MainWindow>,
    models: &Rc<Models>,
) {
    let selector = Rc::new(Selector {
        state: state.clone(),
        window: window.clone(),
        models: models.clone(),
    });
    let s = selector.clone();
    pod.on_select_show(move |show| {
        s.select(|_| Selected {
            show,
            ..Selected::NONE
        });
    });
    let s = selector.clone();
    pod.on_select_year(move |year| {
        s.select(|selected| Selected {
            year,
            month: -1,
            ..selected
        });
    });
    let s = selector.clone();
    pod.on_select_month(move |month| {
        s.select(|selected| Selected { month, ..selected });
    });
    let s = state.clone();
    pod.on_play(move |id| {
        let Ok(raw) = u64::try_from(id) else {
            return;
        };
        let id = EpisodeId(raw);
        // Listed unread and not on the pod: downloaded next, played once
        // downloaded (t-474). Unlisted: played as asked.
        if listed_waits(id) {
            if !library::play_when_ready(id) {
                log::warn!("pod: play of {} dropped", id.0);
            }
            return;
        }
        start(&mut s.borrow_mut(), id);
    });
    let s = state.clone();
    pod.on_pause(move || {
        let status = player::status();
        if let Some(id) = status.episode {
            s.borrow_mut().paused = Some(Paused {
                id,
                show: status.show,
                seek: PausedSeek::new(status.position_s, status.duration_s),
            });
            player::request(Request::Stop);
        }
    });
    let s = state.clone();
    pod.on_resume(move || {
        if let Some(paused) = s.borrow_mut().paused.take() {
            // The waited episode must not cut the resumed one off (t-483).
            library::cancel_pending();
            player::request(Request::Resume {
                id: paused.id,
                shift_s: paused.seek.shift_s(),
                position_s: paused.seek.position_s(),
                duration_s: paused.seek.duration_s(),
            });
        }
    });
    let s = state.clone();
    pod.on_seek_by(move |seconds| {
        // Paused: the player is stopped, so the resume carries the seeks.
        if let Some(paused) = s.borrow_mut().paused.as_mut() {
            paused.seek.seek_by(seconds);
        } else if player::status().episode.is_some() {
            player::seek_by(seconds);
        }
    });
    pod.on_volume_up(|| set_volume(volume().saturating_add(VOLUME_STEP).min(100)));
    pod.on_volume_down(|| set_volume(volume().saturating_sub(VOLUME_STEP)));
    let w = window.clone();
    pod.on_volume_set(move |percent| {
        let percent = u8::try_from(percent.clamp(0, 100)).unwrap_or(100);
        set_volume(percent);
        // Now, not at the next tick: the knob follows the finger (t-287).
        if let Some(ui) = w.upgrade() {
            ui.global::<Pod>().set_volume(i32::from(percent));
        }
    });
    // The cloud of a remote row: downloads without playing (t-486).
    pod.on_download(|id| {
        if let Ok(id) = u64::try_from(id)
            && !library::send(Action::Download(EpisodeId(id)))
        {
            log::warn!("pod: download {id} dropped");
        }
    });
    pod.on_mark_played(|id| {
        let Ok(id) = u64::try_from(id) else {
            return;
        };
        library::cancel_for(EpisodeId(id));
        if !library::send(Action::MarkRead(EpisodeId(id))) {
            log::warn!("pod: mark-played {id} dropped");
        }
    });
    let s = state.clone();
    pod.on_unfollow(move |show| {
        let Ok(raw) = u64::try_from(show) else {
            return;
        };
        let id = SubscriptionId(raw);
        // Queued first: a dropped unfollow leaves playback and selection be.
        if !library::send(Action::Unfollow(id)) {
            log::warn!("pod: unfollow {raw} dropped");
            return;
        }
        // The purge waits (`Busy`, ADR-0052) until the player drops its
        // lease. `playing_show` misses an episode never listed (t-378), so
        // the show the player leased for the playing or paused one counts.
        let paused = s.borrow().paused.as_ref().and_then(|p| p.show);
        let current = paused.or_else(|| player::status().show);
        if library::playing_show() == Some(id) || current == Some(id) {
            stop(&s);
        }
        // A plain `if`: the shared borrow ends before `select` borrows mutably.
        if s.borrow().selected.show == show {
            selector.select(|_| Selected::NONE);
        }
    });
    // Restarts at once: the next boot wipes the settings and the catalogue.
    // The closure turns the `-> !` function into the `()` callback Slint
    // expects.
    pod.on_factory_reset(|| crate::device::request_factory_reset());
    pod.on_power_off(crate::input::request_stop);
    let s = state.clone();
    pod.on_erase_all(move || {
        // Queued first: a dropped erase leaves playback be. The walk starts
        // on a later turn of the library task, so playback stops before it;
        // it waits (`Busy`, ADR-0053) until the player drops its lease.
        if !library::send(Action::EraseAll) {
            log::warn!("pod: erase-all dropped");
            library::erase_failed();
            return;
        }
        stop(&s);
    });
}

/// Stops playback: the player, the paused episode and the playing show.
fn stop(state: &RefCell<State>) {
    state.borrow_mut().paused = None;
    player::request(Request::Stop);
    library::play_show(None);
}

/// The title of `id` among the listed episodes.
fn listed_title(id: EpisodeId) -> Option<SharedString> {
    let snapshot = library::read()?;
    let row = snapshot.library.episodes.iter().find(|e| e.id == id)?;
    Some(row.title.as_str().into())
}

/// Plays `id` now, ending any wait for a download (t-474).
fn start(state: &mut State, id: EpisodeId) {
    library::cancel_pending();
    state.paused = None;
    // Unlisted yet: `push` looks again until the listing has it.
    state.title = listed_title(id).map(|title| (id, title));
    library::play_show(listed_show(id));
    player::request(Request::Play(Some(id)));
}

/// Whether `id` is listed unread and not on the pod: Lire waits for it.
fn listed_waits(id: EpisodeId) -> bool {
    library::read().is_some_and(|snapshot| {
        snapshot
            .library
            .episodes
            .iter()
            .any(|e| e.id == id && !e.read && e.audio != AudioState::Available)
    })
}

/// The show of `id` among the listed episodes.
fn listed_show(id: EpisodeId) -> Option<SubscriptionId> {
    let snapshot = library::read()?;
    let row = snapshot.library.episodes.iter().find(|e| e.id == id)?;
    Some(row.subscription)
}

/// The cover as a Slint image: RGB565 expanded to RGB888.
fn cover_image(cover: &library::Cover) -> Image {
    log::debug!("pod: showing the cover of show {}", cover.show.0);
    let Ok(side) = u32::try_from(COVER_SIDE) else {
        return Image::default();
    };
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(side, side);
    for (out, px) in buffer
        .make_mut_slice()
        .iter_mut()
        .zip(cover.pixels.0.as_chunks::<2>().0)
    {
        let [r, g, b] = rgb565_to_rgb8(*px);
        *out = Rgb8Pixel { r, g, b };
    }
    Image::from_rgb8(buffer)
}

fn push(pod: &Pod<'_>, state: &Rc<RefCell<State>>, models: &Models) {
    let mut state = state.borrow_mut();
    // Lire's episode, now downloaded (t-474).
    if let Some(id) = library::take_ready() {
        start(&mut state, id);
    }
    pod.set_play_pending(library::pending().map_or(-1, |id| int(id.0)));
    let status = player::status();
    if state.playing.is_some() && status.episode.is_none() {
        // An episode stopped: its position or read flag may have changed.
        if !library::send(Action::Refresh) {
            log::warn!("pod: refresh dropped");
        }
    }
    state.playing = status.episode;
    // Another episode started elsewhere (serial console): no longer paused.
    if let (Some(paused), Some(id)) = (&state.paused, status.episode)
        && paused.id != id
    {
        state.paused = None;
    }
    // Paused wins: the player may not have taken the stop yet. `play` and
    // `resume` clear it.
    let (playback, now, position_s, duration_s) = match (&state.paused, status.episode) {
        (Some(paused), _) => (
            PlaybackState::Paused,
            Some(paused.id),
            paused.seek.position_s(),
            paused.seek.duration_s(),
        ),
        (None, Some(id)) => (
            PlaybackState::Playing,
            Some(id),
            status.position_s,
            status.duration_s,
        ),
        (None, None) => (PlaybackState::Stopped, None, 0, 0),
    };
    if let Some(id) = now
        && state.title.as_ref().is_none_or(|(known, _)| *known != id)
    {
        state.title = listed_title(id).map(|title| (id, title));
        // Started from the serial console or not listed at `play`: its
        // show's cover too. Unlisted, this clears the cover each tick until
        // the listing has it; the mirror reads nothing for an unchanged show.
        library::play_show(listed_show(id));
    }
    let title = match (now, &state.title) {
        (Some(id), Some((known, title))) if *known == id => title.clone(),
        _ => SharedString::new(),
    };
    pod.set_playback(playback);
    pod.set_now_playing(now.map_or(-1, |id| int(id.0)));
    pod.set_now_playing_title(title);
    pod.set_position_s(int(position_s.into()));
    pod.set_duration_s(int(duration_s.into()));
    pod.set_volume(i32::from(volume()));
    pod.set_network(match network::link() {
        Link::Offline => NetworkState::Offline,
        Link::Connecting => NetworkState::Connecting,
        Link::Online => NetworkState::Online,
    });
    pod.set_erase_state(match library::erase_status() {
        WalkStatus::Idle => EraseState::Idle,
        WalkStatus::Running => EraseState::Erasing,
        WalkStatus::Failing => EraseState::Failed,
    });
    let battery = battery::state();
    // Unknown: the last known level stays, for the banner's thresholds.
    if let Some(percent) = battery.percent {
        pod.set_battery_percent(i32::from(percent));
    }
    pod.set_battery_known(battery.percent.is_some());
    pod.set_charging(battery.usb_power);

    let cover = library::cover_generation();
    if state.cover != Some(cover) {
        state.cover = Some(cover);
        // Converted outside any lock: `cover` only clones the pointer.
        let image = library::cover().map_or_else(Image::default, |cover| cover_image(&cover));
        pod.set_now_playing_cover(image);
    }

    list(pod, &mut state, models);
    // MVP: #t-275 only the playing episode has a position in seconds.
    let live = now.and_then(|id| {
        let at = state.rows.iter().position(|row| *row == int(id.0))?;
        Some((at, int(position_s.into())))
    });
    if live != state.live {
        let episodes = &*models.episodes;
        if let Some((at, _)) = state.live {
            set_position(episodes, at, 0);
        }
        if let Some((at, position)) = live {
            set_position(episodes, at, position);
        }
        state.live = live;
    }
}

/// Lists the latest snapshot when it or the selection changed, then sets
/// the `selected-*` properties.
fn list(pod: &Pod<'_>, state: &mut State, models: &Models) {
    let listed = (library::generation(), state.selected);
    if state.listed != Some(listed) {
        state.listed = Some(listed);
        pod.set_storage_ready(library::storage_ready());
        // Converted outside any lock: `read` only clones the pointer.
        let snapshot = library::read();
        // Loading screen, not "No shows", until the first listing (t-498).
        pod.set_shows_listed(snapshot.is_some());
        if let Some(snapshot) = snapshot {
            fill(state, models, &snapshot);
            pod.set_unplayed_total(int(unplayed_total(&snapshot.library.shows)));
        }
    }
    pod.set_selected_show(state.shown.show);
    pod.set_selected_year(state.shown.year);
    pod.set_selected_month(state.shown.month);
}

/// Fills the models from `snapshot`. A listing of another selection keeps
/// only what it shares with this one, so going back shows the parent level
/// at once.
fn fill(state: &mut State, models: &Models, snapshot: &Snapshot) {
    let library = &snapshot.library;
    let rows = library.shows.iter().map(show_row).collect();
    sync(&models.shows, rows, |row| row.id);
    let periods = &library.periods;
    let asked = state.selected.selection();
    let listed = snapshot.selected;
    let same_show = asked.show.is_some() && listed.show == asked.show;
    let (keep_years, keep_months, keep_episodes) = if listed == asked {
        resolved(state, periods);
        (true, true, true)
    } else {
        let year = asked.year.is_some() && periods.year == asked.year;
        let month = asked.month.is_some() && periods.month == asked.month;
        (same_show, same_show && year, same_show && year && month)
    };
    let years = periods.years.iter().map(period_row);
    let months = periods.months.iter().map(period_row);
    let rows = library
        .episodes
        .iter()
        .map(|e| episode_row(e, library.lined_up.contains(&e.id)));
    sync(&models.years, kept(keep_years, years), period_key);
    sync(&models.months, kept(keep_months, months), period_key);
    let rows: Vec<Episode> = kept(keep_episodes, rows);
    state.rows = rows.iter().map(|row| row.id).collect();
    state.live = None;
    sync(&models.episodes, rows, |row| row.id);
}

/// Shows the listing of `state.selected` as resolved, and keeps the single
/// year or month it selected, so a later listing still has it (ADR-0042).
fn resolved(state: &mut State, periods: &Periods) {
    state.shown = Selected {
        year: periods.year.map_or(-1, i32::from),
        month: periods.month.map_or(-1, i32::from),
        ..state.selected
    };
    let promoted = Selected {
        year: if state.selected.year < 0 {
            state.shown.year
        } else {
            state.selected.year
        },
        month: if state.selected.month < 0 {
            state.shown.month
        } else {
            state.selected.month
        },
        ..state.selected
    };
    if promoted != state.selected {
        state.selected = promoted;
        library::select(promoted.selection());
    }
}

/// `rows` collected when `keep`, else none.
fn kept<T>(keep: bool, rows: impl Iterator<Item = T>) -> Vec<T> {
    if keep { rows.collect() } else { Vec::new() }
}

fn set_position(episodes: &VecModel<Episode>, at: usize, position_s: i32) {
    if let Some(mut row) = episodes.row_data(at)
        && row.position_s != position_s
    {
        row.position_s = position_s;
        episodes.set_row_data(at, row);
    }
}

/// A Slint `int`, saturating at `i32::MAX`.
fn int(value: u64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn show_row(show: &ShowRow) -> Show {
    Show {
        id: int(show.id.0),
        title: show.title.as_str().into(),
        unplayed: int(show.unplayed.into()),
    }
}

fn period_row(period: &PeriodRow) -> Period {
    Period {
        year: period.year.into(),
        month: period.month.into(),
        episodes: int(period.episodes.into()),
        unplayed: int(period.unplayed.into()),
    }
}

/// A period's row id for `sync`: unique within one list. The same key as
/// the simulator's `bind.rs`, which cannot share this crate's code.
fn period_key(period: &Period) -> i32 {
    period.year * 100 + period.month
}

/// `lined_up`: heading for the pod (`Command::LinedUp`); an unread episode
/// off the pod and not lined up is remote (t-474).
fn episode_row(episode: &EpisodeRow, lined_up: bool) -> Episode {
    let (download, download_percent) = match episode.audio {
        AudioState::Available => (DownloadState::Downloaded, 100),
        // MVP: #t-274 no byte progress in the catalogue yet.
        AudioState::Downloading => (DownloadState::Downloading, 0),
        AudioState::Missing | AudioState::Queued if lined_up => (DownloadState::Queued, 0),
        AudioState::Missing | AudioState::Queued => (DownloadState::Remote, 0),
        // MVP: #t-276 the contract has only queued/downloading/downloaded/
        // failed: audio being deleted or reclaimed reads as queued for now.
        AudioState::Deleting | AudioState::Reclaimed => (DownloadState::Queued, 0),
    };
    Episode {
        id: int(episode.id.0),
        show_id: int(episode.subscription.0),
        title: episode.title.as_str().into(),
        duration_s: episode.duration_seconds.map_or(0, |s| int(s.into())),
        // MVP: #t-275 set by `push` for the playing episode only.
        position_s: 0,
        played: episode.read,
        download,
        download_percent,
    }
}

/// Brings `model` in line with `rows`, touching as little as possible.
///
/// The simulator's `bind::sync`: a changed id sequence replaces the vector
/// (resetting a bound list's scroll), otherwise only differing rows change.
pub(crate) fn sync<T: Clone + PartialEq + 'static>(
    model: &VecModel<T>,
    rows: Vec<T>,
    id: impl Fn(&T) -> i32,
) {
    let same_ids = model.row_count() == rows.len()
        && rows
            .iter()
            .enumerate()
            .all(|(i, row)| model.row_data(i).is_some_and(|old| id(&old) == id(row)));
    if !same_ids {
        model.set_vec(rows);
        return;
    }
    for (i, row) in rows.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&row) {
            model.set_row_data(i, row);
        }
    }
}
