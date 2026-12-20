//! Drives the show search screen over the fake feed host (t-343).
//!
//! The firmware's `src/search_ui.rs` does the same with the same rules:
//! [`theo_podcasts::search::Screen`] holds the state, a query hands the
//! screen a ticket, a periodic push feeds it the answers, ticks it and
//! writes `search-state` / `search-results` into the `Pod` global.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};
use theo_podcasts::search::{self, Phase, Screen};
use theo_sim::backend as fake;

use crate::bind::sync;
use crate::{MainWindow, Pod, SearchResult, SearchState};

/// Pushes before an unanswered query fails: 30 s at 4 pushes a second.
pub const TIMEOUT_PUSHES: u16 = 120;

/// The screen's state and the model its rows are written into.
pub struct Search {
    screen: RefCell<Screen>,
    follow_failed: Cell<bool>,
    results: Rc<VecModel<SearchResult>>,
}

/// The contract's state for the screen's phase.
fn state(phase: Phase) -> SearchState {
    match phase {
        Phase::Idle => SearchState::Idle,
        Phase::Searching => SearchState::Searching,
        Phase::Done => SearchState::Done,
        Phase::Offline => SearchState::Offline,
        Phase::NoTime => SearchState::NoTime,
        Phase::Failed => SearchState::Failed,
    }
}

/// A row's id for `sync`: the feed's FNV-1a hash.
fn key(row: &SearchResult) -> i32 {
    let hash = row.feed.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    i32::from_ne_bytes(hash.to_ne_bytes())
}

impl Search {
    /// Installs the rows model into `pod`.
    pub fn install(pod: &Pod<'_>) -> Rc<Self> {
        let results = Rc::new(VecModel::default());
        pod.set_search_results(ModelRc::from(results.clone()));
        Rc::new(Self {
            screen: RefCell::new(Screen::new(TIMEOUT_PUSHES)),
            follow_failed: Cell::new(false),
            results,
        })
    }

    /// Writes the screen into the `Pod` search members.
    fn write(&self, pod: &Pod<'_>) {
        let screen = self.screen.borrow();
        pod.set_search_state(state(screen.phase()));
        pod.set_follow_failed(self.follow_failed.get());
        let rows = screen
            .hits()
            .iter()
            .map(|hit| SearchResult {
                title: hit.title.as_str().into(),
                feed: hit.feed.as_str().into(),
                followed: hit.followed,
            })
            .collect();
        sync(&self.results, rows, key);
    }

    /// The periodic push (every tick): the answers, then the timeout.
    pub fn push(&self, backend: &mut fake::Backend, pod: &Pod<'_>) {
        {
            let mut screen = self.screen.borrow_mut();
            for answer in backend.take_search_answers() {
                screen.answer(&answer);
            }
            screen.tick();
        }
        self.write(pod);
    }

    /// Registers `search` and `follow-show`; each writes the screen at once,
    /// so the UI never shows the previous answer for the new query.
    pub fn connect(this: &Rc<Self>, backend: &Rc<RefCell<fake::Backend>>, window: &MainWindow) {
        let pod = window.global::<Pod>();
        let (me, b, weak) = (this.clone(), backend.clone(), window.as_weak());
        pod.on_search(move |query| {
            // Slint cannot trim: the contract's `search(query)` is trimmed here.
            let query = query.trim();
            if search::query_url(query).is_err() {
                return;
            }
            let mut backend = b.borrow_mut();
            if backend.network() == fake::Network::Online {
                me.screen.borrow_mut().sent(backend.search(query));
            } else {
                me.screen.borrow_mut().offline();
            }
            me.follow_failed.set(false);
            if let Some(window) = weak.upgrade() {
                me.write(&window.global::<Pod>());
            }
        });
        let (me, b, weak) = (this.clone(), backend.clone(), window.as_weak());
        pod.on_follow_show(move |feed| {
            let followed = b.borrow_mut().follow_feed(&feed);
            if followed {
                me.screen.borrow_mut().followed(&feed);
            }
            me.follow_failed.set(!followed);
            if let Some(window) = weak.upgrade() {
                me.write(&window.global::<Pod>());
            }
        });
    }

    /// The rows written last.
    #[cfg(test)]
    fn rows(&self) -> Vec<SearchResult> {
        use slint::Model as _;
        self.results.iter().collect()
    }
}

#[cfg(test)]
#[path = "bind_search_tests.rs"]
mod bind_search_tests;
