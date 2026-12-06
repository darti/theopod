//! Binds the `Pod` global to the podcast runtime and the player (t-270).
//!
//! Same shape as the simulator's `tools/theo-sim/src/bind.rs`: callbacks
//! only record an intent (they never await), and a 250 ms Slint timer
//! pushes the state, which keeps the contract's 4 Hz cap (ADR-0034).
//! MVP: #t-273 alarm members stay at their defaults (no alarm runtime yet).
use alloc::{rc::Rc, vec::Vec};
use core::cell::RefCell;

use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use theo_podcasts::{
    catalogue::{AudioState, EpisodeId, SubscriptionId},
    listing::{EpisodeRow, ShowRow},
};

use crate::{
    DownloadState, Episode, MainWindow, NetworkState, PlaybackState, Pod, Show,
    device::{
        library::{self, Action},
        network::{self, Link},
        player::{self, Request},
        set_volume, volume,
    },
};

/// Push period: at most 4 property changes a second.
const TICK: core::time::Duration = core::time::Duration::from_millis(250);
/// Volume change per `volume-up` / `volume-down`, in percent.
const VOLUME_STEP: u8 = 10;

/// The paused episode: the player stops, the UI keeps showing it.
#[derive(Debug, Clone)]
struct Paused {
    id: EpisodeId,
    position_s: u32,
    duration_s: u32,
}

#[derive(Debug, Default)]
struct State {
    /// The show the Episodes screen lists; -1 none.
    selected: i32,
    paused: Option<Paused>,
    /// The title of the episode last asked to play, by id.
    title: Option<(EpisodeId, SharedString)>,
    /// Snapshot generation and selection the models show; `None` before
    /// the first push.
    listed: Option<(u32, i32)>,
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
}

/// Connects the callbacks and starts the pushes.
pub fn bind(ui: &MainWindow) -> Binding {
    let pod = ui.global::<Pod>();
    let shows = Rc::new(VecModel::<Show>::default());
    let episodes = Rc::new(VecModel::<Episode>::default());
    pod.set_shows(ModelRc::from(shows.clone()));
    pod.set_episodes(ModelRc::from(episodes.clone()));
    let state = Rc::new(RefCell::new(State {
        selected: -1,
        ..State::default()
    }));
    connect(&pod, &state);
    let timer = Timer::default();
    let window = ui.as_weak();
    timer.start(TimerMode::Repeated, TICK, move || {
        if let Some(ui) = window.upgrade() {
            push(&ui.global::<Pod>(), &state, &shows, &episodes);
        }
    });
    Binding { _timer: timer }
}

fn connect(pod: &Pod<'_>, state: &Rc<RefCell<State>>) {
    let s = state.clone();
    pod.on_select_show(move |id| {
        s.borrow_mut().selected = id;
        library::select(u64::try_from(id).ok().map(SubscriptionId));
    });
    let s = state.clone();
    pod.on_play(move |id| {
        let Ok(raw) = u64::try_from(id) else {
            return;
        };
        let id = EpisodeId(raw);
        let mut state = s.borrow_mut();
        state.paused = None;
        // Unlisted yet: `push` looks again until the listing has it.
        state.title = listed_title(id).map(|title| (id, title));
        player::request(Request::Play(Some(id)));
    });
    let s = state.clone();
    pod.on_pause(move || {
        let status = player::status();
        if let Some(id) = status.episode {
            s.borrow_mut().paused = Some(Paused {
                id,
                position_s: status.position_s,
                duration_s: status.duration_s,
            });
            player::request(Request::Stop);
        }
    });
    let s = state.clone();
    pod.on_resume(move || {
        if let Some(paused) = s.borrow_mut().paused.take() {
            player::request(Request::Play(Some(paused.id)));
        }
    });
    let s = state.clone();
    pod.on_seek_by(move |seconds| {
        // MVP: #t-277 ignored while paused: the player seeks a playing episode.
        if s.borrow().paused.is_none() && player::status().episode.is_some() {
            player::seek_by(seconds);
        }
    });
    pod.on_volume_up(|| set_volume(volume().saturating_add(VOLUME_STEP).min(100)));
    pod.on_volume_down(|| set_volume(volume().saturating_sub(VOLUME_STEP)));
    pod.on_mark_played(|id| {
        if let Ok(id) = u64::try_from(id)
            && !library::send(Action::MarkRead(EpisodeId(id)))
        {
            log::warn!("pod: mark-played {id} dropped");
        }
    });
}

/// The title of `id` among the listed episodes.
fn listed_title(id: EpisodeId) -> Option<SharedString> {
    let snapshot = library::read()?;
    let row = snapshot.library.episodes.iter().find(|e| e.id == id)?;
    Some(row.title.as_str().into())
}

fn push(
    pod: &Pod<'_>,
    state: &Rc<RefCell<State>>,
    shows: &VecModel<Show>,
    episodes: &VecModel<Episode>,
) {
    let mut state = state.borrow_mut();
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
            paused.position_s,
            paused.duration_s,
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
    // MVP: #t-272 no battery source yet: report full and not charging.
    pod.set_battery_percent(100);
    pod.set_charging(false);
    pod.set_selected_show(state.selected);

    let listed = (library::generation(), state.selected);
    if state.listed != Some(listed) {
        state.listed = Some(listed);
        pod.set_storage_ready(library::storage_ready());
        // Converted outside any lock: `read` only clones the pointer.
        if let Some(snapshot) = library::read() {
            let rows = snapshot.library.shows.iter().map(show_row).collect();
            sync(shows, rows, |row| row.id);
            let selected = u64::try_from(state.selected).ok().map(SubscriptionId);
            // A listing of another show is stale: show nothing until ours.
            let rows: Vec<Episode> = if snapshot.selected == selected {
                snapshot.library.episodes.iter().map(episode_row).collect()
            } else {
                Vec::new()
            };
            state.rows = rows.iter().map(|row| row.id).collect();
            state.live = None;
            sync(episodes, rows, |row| row.id);
        }
    }
    // MVP: #t-275 only the playing episode has a position in seconds.
    let live = now.and_then(|id| {
        let at = state.rows.iter().position(|row| *row == int(id.0))?;
        Some((at, int(position_s.into())))
    });
    if live != state.live {
        if let Some((at, _)) = state.live {
            set_position(episodes, at, 0);
        }
        if let Some((at, position)) = live {
            set_position(episodes, at, position);
        }
        state.live = live;
    }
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

fn episode_row(episode: &EpisodeRow) -> Episode {
    let (download, download_percent) = match episode.audio {
        AudioState::Available => (DownloadState::Downloaded, 100),
        // MVP: #t-274 no byte progress in the catalogue yet.
        AudioState::Downloading => (DownloadState::Downloading, 0),
        AudioState::Missing | AudioState::Queued => (DownloadState::Queued, 0),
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
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>, id: impl Fn(&T) -> i32) {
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
