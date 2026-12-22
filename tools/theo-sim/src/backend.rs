//! Fake podcast backend driving the simulated UI.
//!
//! A deliberate, UX-only stand-in for the firmware's `theo-podcasts` rules.
//! Time is injected through [`Backend::tick`]; nothing here touches Slint.

use std::collections::VecDeque;
use std::time::Duration;

use theo_alarm::LocalTime;
use theo_podcasts::catalogue::AUTO_DOWNLOADS;

use crate::alarm::{self, Alarm};
use crate::backend_wifi::FakeWifi;
use crate::catalogue;

pub use periods::{PeriodCount, Published, UNDATED};

/// Download progress gained per simulated second, in percent.
const DOWNLOAD_STEP: u8 = 5;
/// Progress at which a `DownloadFailure` download fails.
const FAILURE_PERCENT: u8 = 40;
/// Seconds between two battery steps.
const BATTERY_PERIOD: u32 = 60;
/// Volume change per button press.
const VOLUME_STEP: u8 = 5;
const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// Simulated situation the device is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// Everything works.
    Normal,
    /// The Wi-Fi air is empty until switched on.
    NoWifi,
    /// Downloads fail once they reach 40 %.
    DownloadFailure,
    /// Storage is ready but holds no shows.
    EmptyLibrary,
    /// Battery starts at 5 %.
    LowBattery,
    /// No SD card is inserted.
    NoCard,
}

impl Scenario {
    /// Every scenario, in menu order.
    pub const ALL: [Scenario; 6] = [
        Scenario::Normal,
        Scenario::NoWifi,
        Scenario::DownloadFailure,
        Scenario::EmptyLibrary,
        Scenario::LowBattery,
        Scenario::NoCard,
    ];

    /// Maps a 1-based menu index to a scenario.
    #[must_use]
    pub fn from_index(index: i32) -> Option<Scenario> {
        let position = usize::try_from(index.checked_sub(1)?).ok()?;
        Self::ALL.get(position).copied()
    }

    /// Returns the label shown in the scenario menu.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Scenario::Normal => "Normal",
            Scenario::NoWifi => "No Wi-Fi",
            Scenario::DownloadFailure => "Download failure",
            Scenario::EmptyLibrary => "Empty library",
            Scenario::LowBattery => "Low battery",
            Scenario::NoCard => "No SD card",
        }
    }
}

/// Download state of one episode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Download {
    /// Waiting for its turn.
    Queued,
    /// In progress, with a percentage.
    Downloading(u8),
    /// On the card and playable.
    Downloaded,
    /// Gave up; never retried.
    Failed,
}

/// Player state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    /// Nothing loaded.
    Stopped,
    /// Audio running.
    Playing,
    /// Audio held at the current position.
    Paused,
}

/// Wi-Fi state, derived from the fake radio's session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    /// No link.
    Offline,
    /// Associating.
    Connecting,
    /// Link is up.
    Online,
}

/// A podcast show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Show {
    /// Unique show id.
    pub id: u32,
    /// Display title.
    pub title: String,
    /// Colour of the fake 96x96 solid cover.
    pub cover_rgb: [u8; 3],
}

/// One episode of a show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Episode {
    /// Unique episode id.
    pub id: u32,
    /// Owning show.
    pub show_id: u32,
    /// Display title.
    pub title: String,
    /// Total length in seconds.
    pub duration_s: u32,
    /// Saved playback position in seconds.
    pub position_s: u32,
    /// Whether it was listened to the end.
    pub played: bool,
    /// Download state.
    pub download: Download,
    /// Publication month (UTC); [`UNDATED`] without a date.
    pub published: Published,
}

/// The simulated device state machine.
#[derive(Debug)]
pub struct Backend {
    scenario: Scenario,
    shows: Vec<Show>,
    episodes: Vec<Episode>,
    /// The episodes taps asked for, oldest first: downloaded next, each once,
    /// at most `theo_podcasts::runtime::MAX_WANTED` (t-463).
    wanted: VecDeque<u32>,
    /// The episode Lire waits for: played once downloaded (t-474).
    play_pending: Option<u32>,
    selected: Option<u32>,
    /// The year and month asked for the selected show (t-286).
    year: Option<u16>,
    month: Option<u8>,
    current: Option<u32>,
    playback: Playback,
    volume: u8,
    wifi: FakeWifi,
    battery: u8,
    battery_s: u32,
    charging: bool,
    carry_ns: u128,
    asleep: bool,
    /// Simulated local wall time.
    now: LocalTime,
    /// The wall time is set (t-338): the pod sets it once online.
    clock_synced: bool,
    alarm: Alarm,
    erase: erase::EraseRun,
    /// The interface language the pod stores (t-415).
    language: theo_wifi::Language,
    search: search::FakeSearch,
}

impl Backend {
    /// Creates a backend in its initial state for a scenario.
    #[must_use]
    pub fn new(scenario: Scenario) -> Self {
        let (shows, episodes) = catalogue::seed(scenario);
        let library = !episodes.is_empty();
        Self {
            scenario,
            shows,
            episodes,
            wanted: VecDeque::new(),
            play_pending: None,
            selected: None,
            year: None,
            month: None,
            current: None,
            playback: Playback::Stopped,
            volume: 61,
            wifi: FakeWifi::new(scenario),
            battery: if scenario == Scenario::LowBattery {
                5
            } else {
                80
            },
            battery_s: 0,
            charging: false,
            carry_ns: 0,
            asleep: false,
            now: alarm::START,
            // Without Wi-Fi since boot the time is not set yet.
            clock_synced: scenario != Scenario::NoWifi,
            alarm: Alarm::seed(library),
            erase: erase::EraseRun::default(),
            language: theo_wifi::Language::Fr,
            search: search::FakeSearch::default(),
        }
    }

    /// Returns the interface language the pod stores.
    #[must_use]
    pub fn language(&self) -> theo_wifi::Language {
        self.language
    }

    /// Stores the interface language; it survives a scenario switch, as
    /// the pod's flash does.
    pub fn set_language(&mut self, language: theo_wifi::Language) {
        self.language = language;
    }

    /// Returns the active scenario.
    #[must_use]
    pub fn scenario(&self) -> Scenario {
        self.scenario
    }

    /// Switches scenario with a full reset, even to the same one.
    pub fn set_scenario(&mut self, scenario: Scenario) {
        let language = self.language;
        *self = Self::new(scenario);
        self.language = language;
    }

    /// Restarts as a blank pod (t-445): no show, no episode, the default
    /// language and Wi-Fi, as after the firmware's factory reset.
    pub fn factory_reset(&mut self) {
        *self = Self::new(Scenario::EmptyLibrary);
    }

    /// Advances simulated time, applying whole seconds one at a time.
    ///
    /// While asleep only the wall clock and the alarm run: the device is
    /// stopped, but the RTC keeps time and a ring wakes it (ADR-0035).
    pub fn tick(&mut self, elapsed: Duration) {
        self.carry_ns = self.carry_ns.saturating_add(elapsed.as_nanos());
        while self.carry_ns >= NANOS_PER_SECOND {
            self.carry_ns -= NANOS_PER_SECOND;
            self.now = self.now.plus_seconds(1);
            if self.asleep {
                self.step_alarm();
            } else {
                self.step_second();
            }
        }
    }

    fn step_second(&mut self) {
        // Downloads see the network as it was at the start of the second.
        self.step_downloads();
        self.step_play_pending();
        self.step_network();
        self.step_battery();
        self.step_playback();
        self.step_alarm();
        self.erase.step();
        self.search.step();
    }

    fn step_network(&mut self) {
        self.wifi.advance(Duration::from_secs(1));
        if self.network() == Network::Online {
            self.clock_synced = true;
        }
    }

    fn step_downloads(&mut self) {
        if self.network() != Network::Online {
            return;
        }
        let failing = self.scenario == Scenario::DownloadFailure;
        if let Some((e, p)) = self.episodes.iter_mut().find_map(|e| match e.download {
            Download::Downloading(p) => Some((e, p)),
            _ => None,
        }) {
            let p = p.saturating_add(DOWNLOAD_STEP);
            e.download = if failing && p >= FAILURE_PERCENT {
                Download::Failed
            } else if p >= 100 {
                Download::Downloaded
            } else {
                Download::Downloading(p)
            };
        } else if let Some(id) = self.next_wanted().or_else(|| self.next_job())
            && let Some(e) = self.episodes.iter_mut().find(|e| e.id == id)
        {
            e.download = Download::Downloading(0);
        }
    }

    /// Mirrors `next_job` (theo-podcasts runtime.rs): one download at a
    /// time; show by show, the first queued among its `AUTO_DOWNLOADS`
    /// newest unread episodes (t-388, t-463).
    fn next_job(&self) -> Option<u32> {
        self.shows.iter().find_map(|show| {
            self.window(show.id)
                .into_iter()
                .find(|e| e.download == Download::Queued)
                .map(|e| e.id)
        })
    }

    /// The show's `AUTO_DOWNLOADS` newest unread episodes, newest first.
    fn window(&self, show: u32) -> Vec<&Episode> {
        let mut unread: Vec<&Episode> = self
            .episodes
            .iter()
            .filter(|e| e.show_id == show && !e.played)
            .collect();
        // Newest first: dated before undated, then date, then id.
        unread.sort_by_key(|e| std::cmp::Reverse((e.published != UNDATED, e.published, e.id)));
        unread.truncate(usize::from(AUTO_DOWNLOADS));
        unread
    }

    fn step_battery(&mut self) {
        self.battery_s += 1;
        if self.battery_s >= BATTERY_PERIOD {
            self.battery_s = 0;
            self.battery = if self.charging {
                self.battery.saturating_add(1).min(100)
            } else {
                self.battery.saturating_sub(1)
            };
        }
    }

    /// Advances only the current episode; others keep their saved position.
    fn step_playback(&mut self) {
        if self.playback != Playback::Playing {
            return;
        }
        if let Some(e) = self.current_mut() {
            e.position_s = e.position_s.saturating_add(1);
            if e.position_s >= e.duration_s {
                self.finish_current();
            }
        }
    }

    fn current_mut(&mut self) -> Option<&mut Episode> {
        let id = self.current?;
        self.episodes.iter_mut().find(|e| e.id == id)
    }

    /// Mirrors the end of episode in player.rs: `PlayStop` saves position 0
    /// and, when `finished`, marks the episode read (t-388, ADR-0055).
    fn finish_current(&mut self) {
        if let Some(e) = self.current_mut() {
            e.played = true;
            e.position_s = 0;
        }
        self.current = None;
        self.playback = Playback::Stopped;
    }

    /// Selects a show and clears its year and month; unknown ids are
    /// ignored.
    pub fn select_show(&mut self, id: u32) {
        if self.shows.iter().any(|s| s.id == id) {
            self.selected = Some(id);
            self.select_year(None);
        }
    }

    /// Starts a downloaded episode from its saved position.
    ///
    /// Mirrors `play_start` (theo-podcasts runtime.rs): only `Available`
    /// audio plays.
    ///
    /// Switching episodes keeps the previous one's position (a UX stand-in
    /// for the firmware's resume rules).
    pub fn play(&mut self, episode: u32) {
        let Some(e) = self.episode(episode) else {
            return;
        };
        let playable = e.download == Download::Downloaded;
        let unread = !e.played;
        self.play_pending = None;
        if !playable && unread {
            // Downloads it next, then plays it (t-474).
            self.want(episode);
            self.play_pending = Some(episode);
            return;
        }
        if !playable || (self.current == Some(episode) && self.playback == Playback::Playing) {
            return;
        }
        self.current = Some(episode);
        self.playback = Playback::Playing;
    }

    /// Stops the pod: ends a ring (a snooze still rings), pauses playback
    /// and freezes everything but the clock and the alarm until
    /// [`Self::wake`] or a ring.
    pub fn sleep(&mut self) {
        self.stop_ringing();
        self.pause();
        self.asleep = true;
    }

    /// Returns whether the pod is stopped.
    #[must_use]
    pub fn asleep(&self) -> bool {
        self.asleep
    }

    /// Wakes the pod: time runs again, playback stays paused.
    pub fn wake(&mut self) {
        self.asleep = false;
    }

    /// Pauses playback; only effective while playing.
    pub fn pause(&mut self) {
        if self.playback == Playback::Playing {
            self.playback = Playback::Paused;
        }
    }

    /// Resumes playback; only effective while paused. Ends Lire's wait:
    /// the waited episode must not cut the resumed one off (t-483).
    pub fn resume(&mut self) {
        if self.playback == Playback::Paused {
            self.play_pending = None;
            self.playback = Playback::Playing;
        }
    }

    /// Moves the position, clamped to the episode; ignored when stopped.
    pub fn seek_by(&mut self, seconds: i32) {
        if self.playback == Playback::Stopped {
            return;
        }
        let Some(e) = self.current_mut() else {
            return;
        };
        let target =
            (i64::from(e.position_s) + i64::from(seconds)).clamp(0, i64::from(e.duration_s));
        // The clamp keeps the value within `0..=duration_s`.
        e.position_s = u32::try_from(target).unwrap_or(e.duration_s);
        if e.position_s >= e.duration_s {
            self.finish_current();
        }
    }

    /// Raises the volume by one step, up to 100.
    pub fn volume_up(&mut self) {
        self.volume = self.volume.saturating_add(VOLUME_STEP).min(100);
    }

    /// Lowers the volume by one step, down to 0.
    pub fn volume_down(&mut self) {
        self.volume = self.volume.saturating_sub(VOLUME_STEP);
    }

    /// Sets the volume, clamped to 0..=100.
    pub fn set_volume(&mut self, percent: i32) {
        self.volume = u8::try_from(percent.clamp(0, 100)).unwrap_or(100);
    }

    /// Marks an episode played; unknown ids are ignored.
    ///
    /// Mirrors `Catalogue::mark_read` (theo-podcasts catalogue.rs): only
    /// `read` changes; the position and playback stay (t-388, ADR-0055).
    pub fn mark_played(&mut self, episode: u32) {
        if let Some(e) = self.episodes.iter_mut().find(|e| e.id == episode) {
            e.played = true;
        }
        self.wanted.retain(|&w| w != episode);
        if self.play_pending == Some(episode) {
            self.play_pending = None;
        }
    }

    /// The oldest tap still unread and queued, as `NextJob` re-checks it.
    fn next_wanted(&mut self) -> Option<u32> {
        while let Some(id) = self.wanted.pop_front() {
            if self
                .episodes
                .iter()
                .any(|e| e.id == id && !e.played && e.download == Download::Queued)
            {
                return Some(id);
            }
        }
        None
    }

    /// Downloads the unread `episode` right after the running download,
    /// retrying a failed one; ignores any other (t-463).
    pub fn want(&mut self, episode: u32) {
        if let Some(e) = self.episodes.iter_mut().find(|e| e.id == episode)
            && !e.played
            && matches!(e.download, Download::Queued | Download::Failed)
        {
            e.download = Download::Queued;
            if !self.wanted.contains(&episode) {
                if self.wanted.len() == theo_podcasts::runtime::MAX_WANTED {
                    self.wanted.pop_front();
                }
                self.wanted.push_back(episode);
            }
        }
    }

    /// Simulator control: the Wi-Fi air comes on (a scan starts) or goes
    /// off (the connection drops).
    pub fn set_wifi(&mut self, available: bool) {
        self.wifi.set_air(available);
    }

    /// Returns whether the Wi-Fi air is on.
    #[must_use]
    pub fn wifi_available(&self) -> bool {
        self.wifi.air()
    }

    /// Returns the fake Wi-Fi radio.
    #[must_use]
    pub fn wifi(&self) -> &FakeWifi {
        &self.wifi
    }

    /// Hands a Wi-Fi request from the Settings screen to the radio.
    pub fn wifi_request(&mut self, request: theo_wifi::Request) {
        self.wifi.request(request);
    }

    /// Simulator control: the charging cable is plugged or unplugged.
    pub fn set_charging(&mut self, charging: bool) {
        self.charging = charging;
    }

    /// Returns whether the SD card is usable.
    #[must_use]
    pub fn storage_ready(&self) -> bool {
        self.scenario != Scenario::NoCard
    }

    /// Returns every show in catalogue order.
    #[must_use]
    pub fn shows(&self) -> &[Show] {
        &self.shows
    }

    /// Counts the unplayed episodes of a show.
    ///
    /// Mirrors `Catalogue::unplayed` (theo-podcasts catalogue_shows.rs):
    /// episodes not marked read.
    #[must_use]
    pub fn unplayed(&self, show: u32) -> usize {
        self.episodes
            .iter()
            .filter(|e| e.show_id == show && !e.played)
            .count()
    }

    /// Returns the selected show id, if any.
    #[must_use]
    pub fn selected_show(&self) -> Option<u32> {
        self.selected
    }

    /// Looks an episode up by id.
    #[must_use]
    pub fn episode(&self, id: u32) -> Option<&Episode> {
        self.episodes.iter().find(|e| e.id == id)
    }

    /// Returns the player state.
    #[must_use]
    pub fn playback(&self) -> Playback {
        self.playback
    }

    /// Returns the playing or paused episode, if any.
    #[must_use]
    pub fn now_playing(&self) -> Option<&Episode> {
        self.current.and_then(|id| self.episode(id))
    }

    /// Returns the show of the playing or paused episode, if any.
    #[must_use]
    pub fn now_playing_show(&self) -> Option<&Show> {
        let show_id = self.now_playing()?.show_id;
        self.shows.iter().find(|s| s.id == show_id)
    }

    /// Returns the output volume, 0 to 100: ramping up while ringing.
    #[must_use]
    pub fn volume(&self) -> u8 {
        self.ring_volume().unwrap_or(self.volume)
    }

    /// Returns the Wi-Fi state: online once the session is connected.
    #[must_use]
    pub fn network(&self) -> Network {
        match theo_wifi::link(self.wifi.state()) {
            theo_wifi::Link::Online => Network::Online,
            theo_wifi::Link::Connecting => Network::Connecting,
            theo_wifi::Link::Offline => Network::Offline,
        }
    }

    /// Returns the battery level, 0 to 100.
    #[must_use]
    pub fn battery_percent(&self) -> u8 {
        self.battery
    }

    /// Returns whether the cable is plugged.
    #[must_use]
    pub fn charging(&self) -> bool {
        self.charging
    }

    /// Returns whether the wall time is set; it is once the pod is online.
    #[must_use]
    pub fn clock_synced(&self) -> bool {
        self.clock_synced
    }
}

#[path = "backend_alarm.rs"]
mod backend_alarm;
#[path = "backend_erase.rs"]
mod erase;
pub use erase::EraseStatus;
#[path = "backend_periods.rs"]
mod periods;
#[path = "backend_play.rs"]
mod play;
#[path = "backend_search.rs"]
mod search;
#[path = "backend_unfollow.rs"]
mod unfollow;

#[cfg(test)]
#[path = "backend_play_tests.rs"]
mod backend_play_tests;
#[cfg(test)]
#[path = "backend_tests.rs"]
mod backend_tests;
