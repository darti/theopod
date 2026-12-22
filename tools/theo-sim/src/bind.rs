//! Maps the fake backend onto the `Pod` global of the firmware UI.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};
use theo_sim::backend as fake;

use crate::{
    DownloadState, Episode, EraseState, Language, NetworkState, Period, PlaybackState, Pod, Show,
};

/// A request raised by the UI through a `Pod` callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// `select-show(id)`.
    SelectShow(i32),
    /// `select-year(year)`; -1 clears it.
    SelectYear(i32),
    /// `select-month(month)`; -1 clears it.
    SelectMonth(i32),
    /// `play(id)`.
    Play(i32),
    /// `pause()`.
    Pause,
    /// `resume()`.
    Resume,
    /// `seek-by(seconds)`.
    SeekBy(i32),
    /// `volume-up()`.
    VolumeUp,
    /// `volume-down()`.
    VolumeDown,
    /// `volume-set(percent)`.
    VolumeSet(i32),
    /// `mark-played(id)`.
    MarkPlayed(i32),
    /// `download(id)` (t-486).
    Download(i32),
    /// `unfollow(id)`.
    Unfollow(i32),
    /// `erase-all()`.
    EraseAll,
}

/// Applies an intent to the backend; negative ids are ignored.
pub fn apply(backend: &mut fake::Backend, intent: Intent) {
    match intent {
        Intent::SelectShow(id) => {
            if let Ok(id) = u32::try_from(id) {
                backend.select_show(id);
            }
        }
        Intent::SelectYear(year) => backend.select_year(u16::try_from(year).ok()),
        Intent::SelectMonth(month) => backend.select_month(u8::try_from(month).ok()),
        Intent::Play(id) => {
            if let Ok(id) = u32::try_from(id) {
                backend.play(id);
            }
        }
        Intent::Pause => backend.pause(),
        Intent::Resume => backend.resume(),
        Intent::SeekBy(seconds) => backend.seek_by(seconds),
        Intent::VolumeUp => backend.volume_up(),
        Intent::VolumeDown => backend.volume_down(),
        Intent::VolumeSet(percent) => backend.set_volume(percent),
        Intent::MarkPlayed(id) => {
            if let Ok(id) = u32::try_from(id) {
                backend.mark_played(id);
            }
        }
        Intent::Download(id) => {
            if let Ok(id) = u32::try_from(id) {
                backend.want(id);
            }
        }
        Intent::Unfollow(id) => {
            if let Ok(id) = u32::try_from(id) {
                backend.unfollow(id);
            }
        }
        Intent::EraseAll => backend.erase_all(),
    }
}

/// The UI's language for a stored one.
pub fn language(language: theo_wifi::Language) -> Language {
    match language {
        theo_wifi::Language::Fr => Language::Fr,
        theo_wifi::Language::En => Language::En,
    }
}

/// The stored language for the UI's, and its name in the intent log.
pub fn stored_language(language: Language) -> (theo_wifi::Language, &'static str) {
    match language {
        Language::Fr => (theo_wifi::Language::Fr, "fr"),
        Language::En => (theo_wifi::Language::En, "en"),
    }
}

/// Converts a backend value to a Slint `int`, saturating at `i32::MAX`.
fn int(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// Builds the row of one show.
#[must_use]
pub fn show_row(backend: &fake::Backend, show: &fake::Show) -> Show {
    Show {
        id: int(show.id),
        title: show.title.as_str().into(),
        unplayed: int(u32::try_from(backend.unplayed(show.id)).unwrap_or(u32::MAX)),
    }
}

/// The sum of `Show.unplayed`, saturated at `i32::MAX`.
#[must_use]
pub fn unplayed_total(shows: &[Show]) -> i32 {
    shows
        .iter()
        .fold(0_i32, |total, show| total.saturating_add(show.unplayed))
}

/// Builds the row of one year or month.
#[must_use]
pub fn period_row(period: &fake::PeriodCount) -> Period {
    Period {
        year: i32::from(period.year),
        month: i32::from(period.month),
        episodes: int(period.episodes),
        unplayed: int(period.unplayed),
    }
}

/// A period's row id for `sync`: unique within one list. The firmware's
/// `src/pod.rs` keys rows the same way.
fn period_key(period: &Period) -> i32 {
    period.year * 100 + period.month
}

/// Builds the row of one episode.
#[must_use]
pub fn episode_row(backend: &fake::Backend, episode: &fake::Episode) -> Episode {
    let (download, download_percent) =
        download_state(&episode.download, backend.lined_up(episode.id));
    Episode {
        id: int(episode.id),
        show_id: int(episode.show_id),
        title: episode.title.as_str().into(),
        duration_s: int(episode.duration_s),
        position_s: int(episode.position_s),
        played: episode.played,
        download,
        download_percent,
    }
}

/// Maps a download to its state and percentage (0 remote/queued/failed,
/// 100 done); a queued one not `lined_up` is remote (t-474).
#[must_use]
pub fn download_state(download: &fake::Download, lined_up: bool) -> (DownloadState, i32) {
    match *download {
        fake::Download::Queued if lined_up => (DownloadState::Queued, 0),
        fake::Download::Queued => (DownloadState::Remote, 0),
        fake::Download::Downloading(percent) => (DownloadState::Downloading, i32::from(percent)),
        fake::Download::Downloaded => (DownloadState::Downloaded, 100),
        fake::Download::Failed => (DownloadState::Failed, 0),
    }
}

/// The wall clock as (day, minute of the day), or (-1, -1) until synced.
///
/// The day counts from 1970-01-01. One out of `i32` (beyond any real date)
/// is unknown too, so both stay -1 together as the contract says.
#[must_use]
pub fn clock(backend: &fake::Backend) -> (i32, i32) {
    let now = backend.now();
    let Ok(day) = i32::try_from(now.day()) else {
        return (-1, -1);
    };
    if !backend.clock_synced() {
        return (-1, -1);
    }
    (day, i32::from(now.minute_of_day()))
}

/// One-line status shown in the control window.
#[must_use]
pub fn summary(backend: &fake::Backend, speed: u32) -> String {
    let network = match backend.network() {
        fake::Network::Offline => "offline",
        fake::Network::Connecting => "connecting",
        fake::Network::Online => "online",
    };
    let playback = match backend.playback() {
        fake::Playback::Stopped => "stopped",
        fake::Playback::Playing => "playing",
        fake::Playback::Paused => "paused",
    };
    let charging = if backend.charging() {
        " (charging)"
    } else {
        ""
    };
    format!(
        "{} | Wi-Fi {network} | battery {}%{charging} | {playback} | x{speed}",
        backend.scenario().name(),
        backend.battery_percent(),
    )
}

/// The models bound to the `Pod` global, installed once.
pub struct PodModels {
    shows: Rc<VecModel<Show>>,
    years: Rc<VecModel<Period>>,
    months: Rc<VecModel<Period>>,
    episodes: Rc<VecModel<Episode>>,
    /// The cover image last built, by show id: rebuilt only when the show
    /// changes.
    cover: RefCell<Option<(u32, Image)>>,
}

// By hand: Slint's `VecModel` has no `Debug`; row counts are what matters.
impl std::fmt::Debug for PodModels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PodModels")
            .field("shows", &self.shows.row_count())
            .field("years", &self.years.row_count())
            .field("months", &self.months.row_count())
            .field("episodes", &self.episodes.row_count())
            .finish()
    }
}

impl PodModels {
    /// Creates the models and hands them to `pod`.
    #[must_use]
    pub fn install(pod: &Pod<'_>) -> Self {
        let models = Self {
            shows: Rc::new(VecModel::default()),
            years: Rc::new(VecModel::default()),
            months: Rc::new(VecModel::default()),
            episodes: Rc::new(VecModel::default()),
            cover: RefCell::new(None),
        };
        pod.set_shows(ModelRc::from(models.shows.clone()));
        pod.set_years(ModelRc::from(models.years.clone()));
        pod.set_months(ModelRc::from(models.months.clone()));
        pod.set_episodes(ModelRc::from(models.episodes.clone()));
        models
    }
}

/// Brings `model` in line with `rows`, touching as little as possible.
///
/// Replaces the whole vector when the id sequence changes (which resets a
/// bound `ListView`'s scroll position), otherwise updates only the rows that
/// differ.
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

/// The fake cover side, as the firmware's 96x96 covers.
const COVER_SIDE: u32 = 96;

/// The cover of the playing show; an empty image when nothing plays.
#[must_use]
pub fn now_playing_cover(backend: &fake::Backend) -> Image {
    backend
        .now_playing_show()
        .map_or_else(Image::default, |show| solid_cover(show.cover_rgb))
}

/// A [`COVER_SIDE`] square of one colour.
/// The contract's state for the fake erase's status.
fn erase_state(status: fake::EraseStatus) -> EraseState {
    match status {
        fake::EraseStatus::Idle => EraseState::Idle,
        fake::EraseStatus::Erasing => EraseState::Erasing,
        fake::EraseStatus::Failed => EraseState::Failed,
    }
}

fn solid_cover([r, g, b]: [u8; 3]) -> Image {
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(COVER_SIDE, COVER_SIDE);
    buffer.make_mut_slice().fill(Rgb8Pixel { r, g, b });
    Image::from_rgb8(buffer)
}

/// Writes the backend state into the `Pod` global.
pub fn push(backend: &fake::Backend, models: &PodModels, pod: &Pod<'_>) {
    pod.set_storage_ready(backend.storage_ready());
    pod.set_selected_show(backend.selected_show().map_or(-1, int));
    pod.set_selected_year(backend.selected_year().map_or(-1, i32::from));
    pod.set_selected_month(backend.selected_month().map_or(-1, i32::from));
    pod.set_playback(match backend.playback() {
        fake::Playback::Stopped => PlaybackState::Stopped,
        fake::Playback::Playing => PlaybackState::Playing,
        fake::Playback::Paused => PlaybackState::Paused,
    });
    let playing = backend.now_playing();
    pod.set_now_playing(playing.map_or(-1, |e| int(e.id)));
    pod.set_play_pending(backend.play_pending().map_or(-1, int));
    pod.set_now_playing_title(playing.map_or("", |e| e.title.as_str()).into());
    let show = backend.now_playing_show().map(|s| s.id);
    let mut cover = models.cover.borrow_mut();
    if cover.as_ref().map(|(id, _)| *id) != show {
        *cover = show.map(|id| (id, now_playing_cover(backend)));
    }
    pod.set_now_playing_cover(
        cover
            .as_ref()
            .map_or_else(Image::default, |(_, i)| i.clone()),
    );
    drop(cover);
    pod.set_position_s(playing.map_or(0, |e| int(e.position_s)));
    pod.set_duration_s(playing.map_or(0, |e| int(e.duration_s)));
    pod.set_volume(i32::from(backend.volume()));
    pod.set_network(match backend.network() {
        fake::Network::Offline => NetworkState::Offline,
        fake::Network::Connecting => NetworkState::Connecting,
        fake::Network::Online => NetworkState::Online,
    });
    pod.set_erase_state(erase_state(backend.erase_status()));
    pod.set_battery_percent(i32::from(backend.battery_percent()));
    pod.set_charging(backend.charging());
    pod.set_clock_synced(backend.clock_synced());
    let (day, minute) = clock(backend);
    pod.set_clock_day(day);
    pod.set_clock_minute(minute);
    pod.set_language(language(backend.language()));

    let shows: Vec<Show> = backend
        .shows()
        .iter()
        .map(|show| show_row(backend, show))
        .collect();
    pod.set_unplayed_total(unplayed_total(&shows));
    sync(&models.shows, shows, |row| row.id);
    let years = backend.years().iter().map(period_row).collect();
    sync(&models.years, years, period_key);
    let months = backend.months().iter().map(period_row).collect();
    sync(&models.months, months, period_key);
    let episodes = backend
        .episodes_of_selected()
        .into_iter()
        .map(|e| episode_row(backend, e))
        .collect();
    sync(&models.episodes, episodes, |row| row.id);
}

/// Builds a callback that applies an intent to the backend.
///
/// It does not push: the 250 ms tick does, which keeps property changes
/// within the contract's 4 Hz cap however fast the input comes.
fn handler(
    backend: &Rc<RefCell<fake::Backend>>,
    intent: impl Fn(i32) -> Intent + 'static,
) -> impl Fn(i32) + 'static {
    let backend = backend.clone();
    move |arg| apply(&mut backend.borrow_mut(), intent(arg))
}

/// Registers every `Pod` callback; each applies its intent, and the next
/// tick pushes the result.
pub fn connect(backend: &Rc<RefCell<fake::Backend>>, pod: &Pod<'_>) {
    let with_id = |intent: fn(i32) -> Intent| handler(backend, intent);
    pod.on_select_show(with_id(Intent::SelectShow));
    pod.on_select_year(with_id(Intent::SelectYear));
    pod.on_select_month(with_id(Intent::SelectMonth));
    pod.on_play(with_id(Intent::Play));
    pod.on_seek_by(with_id(Intent::SeekBy));
    pod.on_mark_played(with_id(Intent::MarkPlayed));
    pod.on_download(with_id(Intent::Download));
    pod.on_unfollow(with_id(Intent::Unfollow));
    pod.on_volume_set(with_id(Intent::VolumeSet));
    let bare = |intent: Intent| {
        let call = handler(backend, move |_| intent);
        move || call(0)
    };
    let b = backend.clone();
    pod.on_choose_language(move |chosen| {
        let (stored, name) = stored_language(chosen);
        eprintln!("choose-language {name}");
        b.borrow_mut().set_language(stored);
    });
    pod.on_pause(bare(Intent::Pause));
    pod.on_resume(bare(Intent::Resume));
    pod.on_volume_up(bare(Intent::VolumeUp));
    pod.on_volume_down(bare(Intent::VolumeDown));
    pod.on_erase_all(bare(Intent::EraseAll));
}

#[cfg(test)]
#[path = "bind_tests.rs"]
mod bind_tests;
