use std::prelude::rust_2024::*;

use embassy_futures::block_on;
use speculoos::prelude::*;

use super::*;
use crate::credentials::{Passphrase, Ssid};
use crate::known::Security;
use crate::test_flash::{ERASE, FaultFlash};

const HEX_PSK: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn list(tag: &str, n: usize) -> KnownNetworks {
    let mut known = KnownNetworks::new();
    for i in 0..n {
        let ssid = format!("{tag}-{i:0>w$}", w = 32 - tag.len() - 1);
        known.remember(
            Ssid::new(&ssid).unwrap(),
            Passphrase::new(HEX_PSK).unwrap(),
            Security::Wpa2,
        );
    }
    known
}

fn snapshot(known: &KnownNetworks) -> Vec<(String, String, Security, u32)> {
    known
        .iter()
        .map(|k| {
            (
                k.ssid.as_str().to_owned(),
                k.passphrase.expose().to_owned(),
                k.security,
                k.rank,
            )
        })
        .collect()
}

fn open(flash: FaultFlash, pages: usize) -> Store<FaultFlash> {
    Store::new(flash, 0..(pages * ERASE) as u32)
}

#[test]
fn store_load_fresh_flash_is_empty() {
    let mut store = open(FaultFlash::new(2), 2);
    let known = block_on(store.load()).unwrap();
    assert_that!(known.len()).is_equal_to(0);
}

#[test]
fn store_save_then_load_round_trips_max_entries() {
    let mut store = open(FaultFlash::new(2), 2);
    let saved = list("net", 5);
    block_on(store.save(&saved)).unwrap();
    let loaded = block_on(store.load()).unwrap();
    assert_that!(snapshot(&loaded)).is_equal_to(snapshot(&saved));
    assert_that!(loaded.len()).is_equal_to(5);
}

#[test]
fn store_save_many_times_survives_page_rollover() {
    let mut store = open(FaultFlash::new(2), 2);
    let mut last = KnownNetworks::new();
    for i in 0..200 {
        last = list(&format!("n{i}"), 1 + i % 5);
        block_on(store.save(&last)).unwrap();
    }
    let loaded = block_on(store.load()).unwrap();
    assert_that!(snapshot(&loaded)).is_equal_to(snapshot(&last));
}

#[test]
fn store_power_loss_at_every_step_keeps_old_or_new_list() {
    let old = list("old", 5);
    let new = list("new", 4);
    // Fill most of a page first so some runs cross a page change.
    let prepare = |fills: usize| {
        let mut store = open(FaultFlash::new(2), 2);
        for _ in 0..fills {
            block_on(store.save(&old)).unwrap();
        }
        store
    };
    for fills in [1, 7, 8, 9, 15] {
        let mut probe = prepare(fills).into_flash();
        probe.reset_ops();
        let mut store = open(probe, 2);
        block_on(store.save(&new)).unwrap();
        let total = store.into_flash().ops();
        assert_that!(total > 0).is_true();
        for n in 0..=total {
            let mut flash = prepare(fills).into_flash();
            flash.fail_after(n);
            let mut store = open(flash, 2);
            let outcome = block_on(store.save(&new));
            let mut flash = store.into_flash();
            flash.heal();
            let mut reopened = open(flash, 2);
            let got = snapshot(&block_on(reopened.load()).unwrap());
            let is_old = got == snapshot(&old);
            let is_new = got == snapshot(&new);
            assert_that!(is_old || is_new).is_true();
            if n == total {
                assert_that!(outcome).is_equal_to(Ok(()));
                assert_that!(is_new).is_true();
            }
        }
    }
}

#[test]
fn store_flash_failure_is_reported() {
    let mut flash = FaultFlash::new(2);
    flash.fail_after(0);
    let mut store = open(flash, 2);
    let outcome = block_on(store.save(&list("net", 2)));
    assert_that!(outcome).is_equal_to(Err(StoreError::Flash));
}

#[test]
fn store_foreign_data_is_corrupt() {
    let mut flash = FaultFlash::new(2);
    flash.fill(0x5A);
    let mut store = open(flash, 2);
    let outcome = block_on(store.load());
    assert_that!(outcome.err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn store_erase_then_load_is_empty() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save(&list("net", 3))).unwrap();
    block_on(store.erase()).unwrap();
    let loaded = block_on(store.load()).unwrap();
    assert_that!(loaded.len()).is_equal_to(0);
}

#[test]
fn store_error_debug_carries_no_passphrase() {
    let text = format!("{:?} {}", StoreError::Flash, StoreError::Corrupt);
    assert_that!(text.as_str()).is_equal_to("Flash stored networks are corrupt");
}
