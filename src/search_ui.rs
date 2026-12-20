//! Binds the `Pod` show search members and `TextEdit.query-ready` (t-343).
//!
//! Same rules as the simulator's `tools/theo-sim/src/bind_search.rs`:
//! [`Screen`] holds the state, a query hands it a ticket, and the 250 ms
//! tick feeds it the network task's answer ([`search::answer`], shared),
//! ticks it and writes `search-state` / `search-results`. The callbacks
//! only queue: a query goes to the network task ([`search::request`]), a
//! follow to the library task ([`Action::Follow`]); neither is awaited.
use alloc::{boxed::Box, rc::Rc, vec::Vec};
use core::cell::{Cell, RefCell};

use slint::{ModelRc, VecModel};
use theo_podcasts::search::{self as rules, Phase, Screen};

use crate::{
    Pod, SearchResult, SearchState, TextEdit,
    device::{
        library::{self, Action},
        network::{self, Link, search},
    },
};

/// Pushes before an unanswered query fails: 30 s at 4 pushes a second.
const TIMEOUT_PUSHES: u16 = 120;

/// The screen's state and the model its rows are written into.
pub struct Search {
    screen: RefCell<Screen>,
    follow_failed: Cell<bool>,
    /// The ticket of the answer applied last: each one is applied once, so
    /// a row followed since stays so.
    applied: Cell<Option<u32>>,
    /// Bumped by each `search`: a follow failure from an older round does
    /// not raise `follow-failed` again (it lasts until the next search).
    round: Cell<u32>,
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
            applied: Cell::new(None),
            round: Cell::new(0),
            results,
        })
    }

    /// Writes the screen into the `Pod` search members; the rows model is
    /// updated in place, keyed by feed.
    fn write(&self, pod: &Pod<'_>) {
        let screen = self.screen.borrow();
        pod.set_search_state(state(screen.phase()));
        pod.set_follow_failed(self.follow_failed.get());
        let rows: Vec<SearchResult> = screen
            .hits()
            .iter()
            .map(|hit| SearchResult {
                title: hit.title.as_str().into(),
                feed: hit.feed.as_str().into(),
                followed: hit.followed,
            })
            .collect();
        crate::pod::sync(&self.results, rows, key);
    }

    /// The 250 ms push: the answer and the ended follows, then the timeout.
    pub fn push(&self, pod: &Pod<'_>) {
        {
            let mut screen = self.screen.borrow_mut();
            if let Some(answer) = search::answer()
                && self.applied.get() != Some(answer.ticket)
            {
                self.applied.set(Some(answer.ticket));
                screen.answer(&answer);
            }
            while let Some(outcome) = library::followed() {
                if outcome.ok {
                    screen.followed(&outcome.feed);
                } else if outcome.round == self.round.get() {
                    self.follow_failed.set(true);
                }
            }
            screen.tick();
        }
        self.write(pod);
    }

    /// Registers `search` and `follow-show`; each writes the screen at once,
    /// so the UI never shows the previous answer for the new query.
    pub fn connect(this: &Rc<Self>, pod: &Pod<'_>, window: slint::Weak<crate::MainWindow>) {
        let (me, weak) = (this.clone(), window.clone());
        pod.on_search(move |query| {
            // Slint cannot trim: the contract's `search(query)` is trimmed here.
            let query = query.trim();
            if rules::query_url(query).is_err() {
                return;
            }
            if network::link() == Link::Offline {
                me.screen.borrow_mut().offline();
            } else if let Some(ticket) = search::request(query) {
                me.screen.borrow_mut().sent(ticket);
            }
            me.follow_failed.set(false);
            me.round.set(me.round.get().wrapping_add(1));
            if let Some(window) = weak.upgrade() {
                me.write(&slint::ComponentHandle::global::<Pod>(&window));
            }
        });
        let (me, weak) = (this.clone(), window);
        pod.on_follow_show(move |feed| {
            let feed = heapless::String::<256>::try_from(feed.as_str()).ok();
            // The outcome comes back through `library::followed`.
            let round = me.round.get();
            let queued = feed.is_some_and(|feed| {
                library::send(Action::Follow {
                    feed: Box::new(feed),
                    round,
                })
            });
            if !queued {
                log::warn!("search: follow dropped");
            }
            me.follow_failed.set(!queued);
            if let Some(window) = weak.upgrade() {
                me.write(&slint::ComponentHandle::global::<Pod>(&window));
            }
        });
    }
}

/// Binds `TextEdit.query-ready`: whether `search` takes the text (pure).
pub fn connect_edit(edit: &TextEdit<'_>) {
    edit.on_query_ready(|text| rules::query_url(&text).is_ok());
}
