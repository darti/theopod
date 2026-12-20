//! The fake feed host of the search screen (t-343): canned answers after a
//! short delay, and following a hit adds a show to the fake catalogue.
//!
//! The queries (trimmed, lowercase) it knows: `odys` finds three shows, one
//! already followed; `zzz` finds none; `offline` is answered offline,
//! `panne` fails and `lent` is never answered (the screen times out);
//! `rebelle` finds a show that cannot be followed. Any other query finds
//! nothing.

use heapless::{String, Vec};
use theo_podcasts::search::{Answer, Hit, MAX_RESULTS, Phase};

use super::{Backend, Show};

/// Seconds between a query and its answer.
pub const SEARCH_SECONDS: u64 = 1;

/// The followed show of the `odys` answer.
const FEED_SUIVIE: &str = "https://example.org/odyssees-suivies/rss.xml";
/// The hit whose follow fails.
pub const FEED_REBELLE: &str = "https://example.org/rebelle/rss.xml";

const ODYS: [(&str, &str); 3] = [
    (
        "Les Odyssées de la mer",
        "https://example.org/odyssees-mer/rss.xml",
    ),
    (
        "Odyssée du temps qui passe, une émission pour écouter l'histoire",
        "https://example.org/odyssees-temps/rss.xml",
    ),
    ("Odyssées suivies", FEED_SUIVIE),
];

/// Cover colours of the shows added by a follow.
const COVERS: [[u8; 3]; 3] = [[0x6b, 0x5b, 0xd9], [0x2b, 0xa3, 0xa3], [0xc9, 0x9a, 0x2e]];

/// The tickets, the waiting answers and the followed feeds.
#[derive(Debug)]
pub(super) struct FakeSearch {
    ticket: u32,
    /// Every query sent, in order.
    queries: std::vec::Vec<std::string::String>,
    /// Seconds left before an answer is ready.
    waiting: std::vec::Vec<(u64, Answer)>,
    ready: std::vec::Vec<Answer>,
    followed: std::vec::Vec<std::string::String>,
}

impl Default for FakeSearch {
    fn default() -> Self {
        Self {
            ticket: 0,
            queries: std::vec::Vec::new(),
            waiting: std::vec::Vec::new(),
            ready: std::vec::Vec::new(),
            // The `odys` hit the child already follows.
            followed: vec![FEED_SUIVIE.to_owned()],
        }
    }
}

impl FakeSearch {
    /// One simulated second.
    pub(super) fn step(&mut self) {
        for (left, _) in &mut self.waiting {
            *left = left.saturating_sub(1);
        }
        let (due, waiting): (std::vec::Vec<_>, std::vec::Vec<_>) =
            self.waiting.drain(..).partition(|(left, _)| *left == 0);
        self.waiting = waiting;
        self.ready.extend(due.into_iter().map(|(_, a)| a));
    }

    fn hit(&self, title: &str, feed: &str) -> Hit {
        Hit {
            title: String::try_from(title).unwrap_or_default(),
            feed: String::try_from(feed).unwrap_or_default(),
            followed: self.followed.iter().any(|f| f == feed),
        }
    }

    /// The canned outcome of `query`; `None`: never answered.
    fn outcome(&self, query: &str) -> Option<Result<Vec<Hit, MAX_RESULTS>, Phase>> {
        let hits = |list: &[(&str, &str)]| {
            list.iter()
                .map(|(title, feed)| self.hit(title, feed))
                .collect::<Vec<_, MAX_RESULTS>>()
        };
        match query.trim().to_lowercase().as_str() {
            "lent" => None,
            "offline" => Some(Err(Phase::Offline)),
            "panne" => Some(Err(Phase::Failed)),
            "heure" => Some(Err(Phase::NoTime)),
            "odys" => Some(Ok(hits(&ODYS))),
            "rebelle" => Some(Ok(hits(&[("Émission rebelle", FEED_REBELLE)]))),
            _ => Some(Ok(Vec::new())),
        }
    }
}

impl Backend {
    /// Sends a search and returns its ticket; the answer comes
    /// [`SEARCH_SECONDS`] later, through [`Backend::take_search_answers`].
    pub fn search(&mut self, query: &str) -> u32 {
        self.search.ticket += 1;
        let ticket = self.search.ticket;
        self.search.queries.push(query.to_owned());
        if let Some(outcome) = self.search.outcome(query) {
            self.search
                .waiting
                .push((SEARCH_SECONDS, Answer { ticket, outcome }));
        }
        ticket
    }

    /// Every query sent so far, in order.
    #[must_use]
    pub fn search_queries(&self) -> &[std::string::String] {
        &self.search.queries
    }

    /// The answers that arrived since the last call, oldest first.
    pub fn take_search_answers(&mut self) -> std::vec::Vec<Answer> {
        std::mem::take(&mut self.search.ready)
    }

    /// Follows the show of `feed`: one show joins the catalogue, once per
    /// feed. `false` when the show cannot be added.
    pub fn follow_feed(&mut self, feed: &str) -> bool {
        if feed == FEED_REBELLE {
            return false;
        }
        if self.search.followed.iter().any(|f| f == feed) {
            return true;
        }
        let title = ODYS
            .iter()
            .find(|(_, f)| *f == feed)
            .map_or(feed, |(t, _)| t);
        let id = self.shows.iter().map(|s| s.id).max().map_or(1, |id| id + 1);
        self.shows.push(Show {
            id,
            title: title.to_owned(),
            cover_rgb: COVERS[self.shows.len() % COVERS.len()],
        });
        self.search.followed.push(feed.to_owned());
        true
    }
}

#[cfg(test)]
#[path = "backend_search_tests.rs"]
mod backend_search_tests;
