use std::prelude::rust_2024::*;

use speculoos::prelude::*;

use super::*;
use crate::credentials::Ssid;

/// Known network names: as many as the store holds.
const NAMES: [&str; MAX_KNOWN] = ["Maison", "Bureau", "Gare", "Café", "École"];

type Queue = heapless::Vec<Request, QUEUE>;

fn ssid(name: &str) -> Ssid {
    Ssid::new(name).expect("valid test name")
}

fn connect(name: &str) -> Request {
    Request::Connect {
        ssid: ssid(name),
        passphrase: None,
    }
}

fn forget(name: &str) -> Request {
    Request::Forget(ssid(name))
}

/// A compact name for each queued request, for whole-queue assertions.
fn kinds(queue: &Queue) -> Vec<String> {
    queue
        .iter()
        .map(|request| match request {
            Request::Scan => "scan".to_owned(),
            Request::Connect { ssid, .. } => format!("connect {}", ssid.as_str()),
            Request::Forget(ssid) => format!("forget {}", ssid.as_str()),
            Request::Cancel => "cancel".to_owned(),
            Request::Power(on) => format!("power {on}"),
        })
        .collect()
}

fn filled(requests: Vec<Request>) -> Queue {
    let mut queue = Queue::new();
    for request in requests {
        admit(&mut queue, request);
    }
    queue
}

#[test]
fn queue_second_scan_is_merged() {
    let mut queue = filled(vec![Request::Scan, connect("Maison")]);

    assert_that!(admit(&mut queue, Request::Scan)).is_equal_to(Admission::Merged);
    assert_that!(kinds(&queue)).is_equal_to(vec!["scan".to_owned(), "connect Maison".to_owned()]);
}

#[test]
fn queue_same_forget_is_merged() {
    let mut queue = filled(vec![forget("Gare")]);

    assert_that!(admit(&mut queue, forget("Gare"))).is_equal_to(Admission::Merged);
    assert_that!(admit(&mut queue, forget("Café"))).is_equal_to(Admission::Queued);
    assert_that!(queue.len()).is_equal_to(2);
}

#[test]
fn queue_second_cancel_moves_to_the_end() {
    let mut queue = filled(vec![Request::Cancel, Request::Scan, forget("Gare")]);

    assert_that!(admit(&mut queue, Request::Cancel)).is_equal_to(Admission::Replaced(0));
    assert_that!(kinds(&queue)).is_equal_to(vec![
        "scan".to_owned(),
        "forget Gare".to_owned(),
        "cancel".to_owned(),
    ]);
}

#[test]
fn queue_full_drops_the_oldest_scan_first() {
    let mut queue = filled(vec![
        connect("Maison"),
        Request::Scan,
        connect("Bureau"),
        forget("Gare"),
        connect("Café"),
        forget("École"),
        forget("Bureau"),
    ]);

    assert_that!(admit(&mut queue, connect("École"))).is_equal_to(Admission::Replaced(1));
    assert_that!(kinds(&queue)).does_not_contain("scan".to_owned());
    assert_that!(kinds(&queue)).contains("connect Maison".to_owned());
}

#[test]
fn queue_full_without_scan_drops_the_oldest_connect() {
    let mut queue = filled(vec![
        connect("Maison"),
        forget("Gare"),
        connect("Bureau"),
        connect("Café"),
        forget("École"),
        connect("Gare"),
        connect("École"),
    ]);

    assert_that!(admit(&mut queue, forget("Maison"))).is_equal_to(Admission::Replaced(0));
    assert_that!(kinds(&queue).first().cloned()).is_equal_to(Some("forget Gare".to_owned()));
    assert_that!(kinds(&queue).last().cloned()).is_equal_to(Some("forget Maison".to_owned()));
}

#[test]
fn queue_full_cancel_drops_every_connect() {
    let mut queue = filled(vec![
        connect("Maison"),
        forget("Gare"),
        connect("Bureau"),
        connect("Café"),
        forget("École"),
        connect("Gare"),
        connect("École"),
    ]);

    assert_that!(admit(&mut queue, Request::Cancel)).is_equal_to(Admission::Queued);
    assert_that!(kinds(&queue)).is_equal_to(vec![
        "forget Gare".to_owned(),
        "forget École".to_owned(),
        "cancel".to_owned(),
    ]);
}

#[test]
fn queue_full_without_scan_refuses_a_scan() {
    let mut queue = filled(
        NAMES
            .iter()
            .map(|name| connect(name))
            .chain([forget("Maison"), forget("Gare")])
            .collect(),
    );

    assert_that!(admit(&mut queue, Request::Scan)).is_equal_to(Admission::Refused);
    assert_that!(queue.len()).is_equal_to(QUEUE);
}

/// The queued `Power`, the only one there may be.
fn queued_power(queue: &Queue) -> Option<String> {
    let mut powers = kinds(queue).into_iter().filter(|k| k.starts_with("power"));
    let first = powers.next();
    assert_that!(powers.next()).is_none();
    first
}

/// Every request a sequence may hold: the cases [`admit`] tells apart.
fn alphabet() -> Vec<Request> {
    let mut all = vec![
        Request::Scan,
        Request::Cancel,
        Request::Power(false),
        Request::Power(true),
    ];
    for name in NAMES {
        all.push(connect(name));
        all.push(forget(name));
    }
    all
}

#[test]
fn queue_any_sequence_never_refuses_or_drops_cancel_power_and_forget() {
    let alphabet = alphabet();
    // Deterministic pseudo-random sequences (64-bit LCG).
    let mut seed: u64 = 0x5eed;
    for round in 0..2_000 {
        let mut queue = Queue::new();
        for step in 0..24 {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let request = alphabet[(seed >> 33) as usize % alphabet.len()].clone();
            let sticky = matches!(
                request,
                Request::Cancel | Request::Forget(_) | Request::Power(_)
            );
            let power = match request {
                Request::Power(on) => Some(format!("power {on}")),
                _ => queued_power(&queue),
            };
            let before = kinds(&queue);
            let admission = admit(&mut queue, request);
            let after = kinds(&queue);
            let label = format!("round {round}, step {step}: {before:?} -> {after:?}");
            if sticky {
                assert_that!(admission)
                    .named(&label)
                    .is_not_equal_to(Admission::Refused);
            }
            // The last `Power` asked for is the one that stays.
            assert_that!(queued_power(&queue))
                .named(&label)
                .is_equal_to(power);
            for kept in before
                .iter()
                .filter(|k| k.starts_with("forget") || *k == "cancel")
            {
                assert_that!(after).named(&label).contains(kept.clone());
            }
        }
    }
}

#[test]
fn queue_tickets_count_from_one_in_admission_order() {
    let mut queue = super::Queue::new();

    assert_that!(queue.push(connect("Maison"))).is_equal_to(Ok(1));
    assert_that!(queue.push(Request::Scan)).is_equal_to(Ok(2));
    let taken = queue
        .pop()
        .map(|(ticket, request)| (ticket, kinds_of(&request)));
    assert_that!(taken).is_equal_to(Some((1, "connect Maison".to_owned())));
    let taken = queue
        .pop()
        .map(|(ticket, request)| (ticket, kinds_of(&request)));
    assert_that!(taken).is_equal_to(Some((2, "scan".to_owned())));
    assert_that!(queue.pop()).is_none();
}

#[test]
fn queue_merged_request_has_no_ticket() {
    let mut queue = super::Queue::new();
    assert_that!(queue.push(Request::Scan)).is_equal_to(Ok(1));

    assert_that!(queue.push(Request::Scan)).is_equal_to(Err(Admission::Merged));
    assert_that!(queue.push(connect("Gare"))).is_equal_to(Ok(2));
}

// Regression (t-342): the Wi-Fi screen waits for its `Connect`'s ticket; a
// dropped request must take its ticket along, so later ones keep theirs.
#[test]
fn queue_replaced_request_takes_its_ticket_along() {
    let mut queue = super::Queue::new();
    assert_that!(queue.push(Request::Scan)).is_equal_to(Ok(1));
    for (offset, name) in (2_u32..).zip(NAMES.iter()) {
        assert_that!(queue.push(forget(name))).is_equal_to(Ok(offset));
    }
    assert_that!(queue.push(Request::Power(true))).is_equal_to(Ok(7));

    // Full: the Scan (ticket 1) makes room.
    assert_that!(queue.push(connect("Maison"))).is_equal_to(Ok(8));
    let tickets: Vec<u32> = core::iter::from_fn(|| queue.pop().map(|(ticket, _)| ticket)).collect();
    assert_that!(tickets).is_equal_to(vec![2, 3, 4, 5, 6, 7, 8]);
}

fn kinds_of(request: &Request) -> String {
    let mut queue = Queue::new();
    let _ = queue.push(request.clone());
    kinds(&queue).remove(0)
}

#[test]
fn queue_clear_drops_requests_and_keeps_counting() {
    let mut queue = super::Queue::new();
    let _ = queue.push(connect("Maison"));
    queue.clear();

    assert_that!(queue.pop()).is_none();
    assert_that!(queue.push(Request::Scan)).is_equal_to(Ok(2));
}

// Regression (t-342): a `Cancel` queued behind a `Connect` let the `Connect`
// run first: the pod left its network before the `Cancel` cut the attempt.
#[test]
fn push_cancel_with_queued_connect_drops_connect() {
    let mut queue = super::Queue::new();
    assert_that!(queue.push(connect("Maison"))).is_equal_to(Ok(1));
    assert_that!(queue.push(Request::Scan)).is_equal_to(Ok(2));
    assert_that!(queue.push(connect("Bureau"))).is_equal_to(Ok(3));

    assert_that!(queue.push(Request::Cancel)).is_equal_to(Ok(4));
    let taken: Vec<(u32, String)> = core::iter::from_fn(|| queue.pop())
        .map(|(ticket, request)| (ticket, kinds_of(&request)))
        .collect();
    assert_that!(taken).is_equal_to(vec![(2, "scan".to_owned()), (4, "cancel".to_owned())]);
}

// Regression (t-342): the screen waits for its `Connect`'s ticket; the
// `Cancel` that drops it is handled later, so the wait still ends.
#[test]
fn push_cancel_after_screen_connect_releases_held_on_cancel_ticket() {
    use crate::screen::Held;
    use crate::session::{State, View};

    let offline = |attempt_id| View {
        current: None,
        attempt: None,
        state: State::Offline,
        scanning: false,
        nearby: heapless::Vec::new(),
        away: heapless::Vec::new(),
        rejected: heapless::Vec::new(),
        last_failure: None,
        attempt_id,
    };
    let mut queue = super::Queue::new();
    let mut held = Held::new(10);
    let _ = held.next(offline(0), 0);
    let sent = queue.push(connect("Maison"));
    assert_that!(sent).is_equal_to(Ok(1));
    held.sent(1);

    let cancel = queue.push(Request::Cancel);
    let handled = queue.pop().map(|(ticket, _)| ticket);
    assert_that!(handled).is_equal_to(cancel.ok());
    assert_that!(queue.pop()).is_none();
    let latest = offline(1);
    assert_that!(held.next(latest.clone(), 2).cloned()).is_equal_to(Some(latest));
}

#[test]
fn push_cancel_across_ticket_wrap_keeps_counting() {
    let mut queue = super::Queue::new();
    queue.issued = u32::MAX - 1;
    assert_that!(queue.push(connect("Maison"))).is_equal_to(Ok(u32::MAX));

    assert_that!(queue.push(Request::Cancel)).is_equal_to(Ok(0));
    assert_that!(queue.pop().map(|(ticket, _)| ticket)).is_equal_to(Some(0));
    assert_that!(queue.push(Request::Scan)).is_equal_to(Ok(1));
}

#[test]
fn queue_cancel_after_admit_leaves_no_connect() {
    let alphabet = alphabet();
    let mut seed: u64 = 0xca9c;
    for round in 0..500 {
        let mut queue = Queue::new();
        for _ in 0..24 {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let request = alphabet[(seed >> 33) as usize % alphabet.len()].clone();
            let cancel = matches!(request, Request::Cancel);
            admit(&mut queue, request);
            if cancel {
                assert_that!(kinds(&queue).iter().any(|k| k.starts_with("connect")))
                    .named(&format!("round {round}"))
                    .is_false();
            }
        }
    }
}

#[test]
fn queue_opposite_power_replaces_the_queued_one() {
    let mut queue = filled(vec![Request::Power(false), forget("Gare")]);

    assert_that!(admit(&mut queue, Request::Power(true))).is_equal_to(Admission::Replaced(0));
    assert_that!(kinds(&queue))
        .is_equal_to(vec!["forget Gare".to_owned(), "power true".to_owned()]);
}

#[test]
fn queue_same_power_is_merged() {
    // Moved behind the `Connect`, the second would let it run while off.
    let mut queue = filled(vec![Request::Power(true), connect("Gare")]);

    assert_that!(admit(&mut queue, Request::Power(true))).is_equal_to(Admission::Merged);
    assert_that!(kinds(&queue))
        .is_equal_to(vec!["power true".to_owned(), "connect Gare".to_owned()]);
}

#[test]
fn queue_power_off_drops_every_connect() {
    let mut queue = filled(vec![connect("Gare"), Request::Scan, connect("Bureau")]);

    assert_that!(admit(&mut queue, Request::Power(false))).is_equal_to(Admission::Queued);
    assert_that!(kinds(&queue)).is_equal_to(vec!["scan".to_owned(), "power false".to_owned()]);
}
