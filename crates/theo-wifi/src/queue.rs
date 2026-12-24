//! Admission of user requests into the firmware's bounded request queue.
//!
//! The UI fills the queue and the network task drains it, sometimes after
//! tens of seconds. A full queue drops a `Scan` first, then the oldest
//! `Connect`, which a newer request supersedes. A `Cancel` drops every
//! queued `Connect`: run first, one would leave the current network before
//! the `Cancel` cut it, and so does a `Power(false)`. A `Cancel`, a
//! `Forget` or a `Power` is never dropped: a repeated one merges with the
//! queued one, and the last `Power` wins. Removals go through
//! [`crate::wipe`], so no dropped passphrase stays in the queue's memory.

use crate::known::MAX_KNOWN;
use crate::session::Request;
use crate::wipe;

/// Queue capacity that never refuses a `Cancel`, a `Power` or a known
/// network's `Forget`.
///
/// Without a `Scan` or a `Connect` to drop, the queue holds at most one
/// `Cancel`, one `Power` and one `Forget` per known network.
pub const QUEUE: usize = MAX_KNOWN + 2;

/// What [`admit`] did with a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// Appended to the queue, after the `Connect`s a `Cancel` or a
    /// `Power(false)` drops.
    Queued,
    /// The same queued request already covers it.
    Merged,
    /// Appended after removing the queued request at that index.
    ///
    /// The index counts after the `Connect`s dropped first.
    Replaced(usize),
    /// Not queued: nothing in the queue may make room for it.
    Refused,
}

/// Admits `request` into `queue`, dropping a `Scan` or a `Connect` if full.
///
/// A `Cancel` or a `Power(false)` first drops every queued `Connect`. A
/// second `Cancel` replaces the queued one at the end: cancelling later
/// covers every attempt the earlier one would have cut. The opposite
/// `Power` replaces the queued one the same way.
pub fn admit<const N: usize>(queue: &mut heapless::Vec<Request, N>, request: Request) -> Admission {
    admit_tracked(queue, request, |_| ())
}

/// [`admit`], calling `removed` with the index of each request it drops.
fn admit_tracked<const N: usize>(
    queue: &mut heapless::Vec<Request, N>,
    request: Request,
    mut removed: impl FnMut(usize),
) -> Admission {
    let same = |queued: &Request| match (queued, &request) {
        (Request::Scan, Request::Scan) => true,
        (Request::Forget(a), Request::Forget(b)) => a == b,
        (Request::Power(a), Request::Power(b)) => a == b,
        _ => false,
    };
    if queue.iter().any(same) {
        return Admission::Merged;
    }
    if matches!(request, Request::Cancel | Request::Power(false)) {
        while let Some(index) = queue
            .iter()
            .position(|r| matches!(r, Request::Connect { .. }))
        {
            // Dropped here, zeroing its passphrase.
            wipe::remove(queue, index);
            removed(index);
        }
    }
    let victim = match request {
        Request::Cancel => queue.iter().position(|r| matches!(r, Request::Cancel)),
        Request::Power(_) => queue.iter().position(|r| matches!(r, Request::Power(_))),
        _ => None,
    };
    let victim = victim.or_else(|| {
        if !queue.is_full() {
            return None;
        }
        queue
            .iter()
            .position(|r| matches!(r, Request::Scan))
            .or_else(|| match request {
                Request::Scan => None,
                _ => queue
                    .iter()
                    .position(|r| matches!(r, Request::Connect { .. })),
            })
    });
    let admitted = match victim {
        Some(index) => {
            wipe::remove(queue, index);
            removed(index);
            Admission::Replaced(index)
        }
        None => Admission::Queued,
    };
    match queue.push(request) {
        Ok(()) => admitted,
        Err(_) => Admission::Refused,
    }
}

/// The request queue, each request numbered by a ticket.
///
/// Tickets count from 1 in admission order, wrapping, so the ticket of
/// the last request taken tells which requests were handled.
#[derive(Debug, Default)]
pub struct Queue {
    requests: heapless::Vec<Request, QUEUE>,
    tickets: heapless::Vec<u32, QUEUE>,
    issued: u32,
}

impl Queue {
    /// An empty queue.
    pub const fn new() -> Self {
        Self {
            requests: heapless::Vec::new(),
            tickets: heapless::Vec::new(),
            issued: 0,
        }
    }

    /// Admits `request` ([`admit`]): its ticket, or why it has none.
    ///
    /// A merged request has no ticket of its own: the queued one covers it.
    pub fn push(&mut self, request: Request) -> Result<u32, Admission> {
        let tickets = &mut self.tickets;
        let admission = admit_tracked(&mut self.requests, request, |index| {
            tickets.remove(index);
        });
        match admission {
            Admission::Queued | Admission::Replaced(_) => {
                self.issued = self.issued.wrapping_add(1);
                // `admit` keeps one request per ticket, so this always fits.
                let _ = self.tickets.push(self.issued);
                Ok(self.issued)
            }
            Admission::Merged | Admission::Refused => Err(admission),
        }
    }

    /// Drops every queued request (a `Connect`'s passphrase with it).
    ///
    /// Tickets keep counting, so a ticket handled before stays reached.
    pub fn clear(&mut self) {
        self.requests.clear();
        self.tickets.clear();
    }

    /// Takes the oldest request, with its ticket.
    pub fn pop(&mut self) -> Option<(u32, Request)> {
        if self.requests.is_empty() {
            return None;
        }
        Some((self.tickets.remove(0), wipe::remove(&mut self.requests, 0)))
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod queue_tests;
