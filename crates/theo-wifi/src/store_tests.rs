use std::prelude::rust_2024::*;

use embassy_futures::block_on;
use speculoos::prelude::*;

use super::*;
use crate::credentials::{Passphrase, Ssid};
use crate::known::Security;
use crate::test_flash::{ERASE, FaultFlash};
use embedded_storage_async::nor_flash::ReadNorFlash;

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
    assert_that!(text.as_str()).is_equal_to("Flash stored record is corrupt");
}

fn put_raw(store: &mut Store<FaultFlash>, key: u8, bytes: &[u8]) {
    block_on(store.map.store_item(&mut store.buffer[..], &key, &bytes)).unwrap();
}

#[test]
fn store_language_absent_is_none() {
    let mut store = open(FaultFlash::new(2), 2);
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(None));
}

#[test]
fn store_language_survives_reboot() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save_language(Language::En)).unwrap();
    let mut reopened = open(store.into_flash(), 2);
    assert_that!(block_on(reopened.load_language())).is_equal_to(Ok(Some(Language::En)));
}

#[test]
fn store_language_overwrite_keeps_last() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save_language(Language::Fr)).unwrap();
    block_on(store.save_language(Language::En)).unwrap();
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(Some(Language::En)));
}

// Regression (t-415): the language and the networks are separate records.
#[test]
fn store_language_keeps_networks() {
    let saved = list("net", 3);
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save(&saved)).unwrap();
    block_on(store.save_language(Language::En)).unwrap();
    assert_that!(snapshot(&block_on(store.load()).unwrap())).is_equal_to(snapshot(&saved));
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(Some(Language::En)));

    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save_language(Language::Fr)).unwrap();
    block_on(store.save(&saved)).unwrap();
    assert_that!(snapshot(&block_on(store.load()).unwrap())).is_equal_to(snapshot(&saved));
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(Some(Language::Fr)));
}

// Regression (t-415): the map's page rotation must carry the language record.
#[test]
fn store_language_survives_page_migration() {
    let flash = FaultFlash::new(2);
    let pages = flash.capacity() / ERASE;
    let mut store = open(flash, pages);
    block_on(store.save_language(Language::En)).unwrap();
    let mut last = KnownNetworks::new();
    for i in 0..(pages * 40) {
        last = list(&format!("n{i}"), 1 + i % 5);
        block_on(store.save(&last)).unwrap();
    }
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(Some(Language::En)));
    assert_that!(snapshot(&block_on(store.load()).unwrap())).is_equal_to(snapshot(&last));
}

#[test]
fn store_language_unknown_code_is_none() {
    let mut store = open(FaultFlash::new(2), 2);
    put_raw(&mut store, LANGUAGE_KEY, &[LANGUAGE_VERSION, 9]);
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(None));
}

#[test]
fn store_corrupt_language_bad_version() {
    let saved = list("net", 2);
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save(&saved)).unwrap();
    put_raw(&mut store, LANGUAGE_KEY, &[7, 0]);
    assert_that!(block_on(store.load_language())).is_equal_to(Err(StoreError::Corrupt));
    assert_that!(snapshot(&block_on(store.load()).unwrap())).is_equal_to(snapshot(&saved));
}

#[test]
fn store_corrupt_language_bad_length() {
    let saved = list("net", 2);
    for bytes in [&[LANGUAGE_VERSION][..], &[LANGUAGE_VERSION, 0, 0][..]] {
        let mut store = open(FaultFlash::new(2), 2);
        block_on(store.save(&saved)).unwrap();
        put_raw(&mut store, LANGUAGE_KEY, bytes);
        assert_that!(block_on(store.load_language())).is_equal_to(Err(StoreError::Corrupt));
        assert_that!(snapshot(&block_on(store.load()).unwrap())).is_equal_to(snapshot(&saved));
    }
}

#[test]
fn store_map_corrupt_language_is_corrupt() {
    let mut flash = FaultFlash::new(2);
    flash.fill(0x5A);
    let mut store = open(flash, 2);
    assert_that!(block_on(store.load_language())).is_equal_to(Err(StoreError::Corrupt));
}

// Regression (t-415): erasing the networks (forget all) keeps the language.
#[test]
fn store_remove_networks_keeps_language() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save(&list("net", 3))).unwrap();
    block_on(store.save_language(Language::Fr)).unwrap();
    block_on(store.remove_networks()).unwrap();
    assert_that!(block_on(store.load()).unwrap().len()).is_equal_to(0);
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(Some(Language::Fr)));
}

#[test]
fn store_erase_clears_language() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save_language(Language::En)).unwrap();
    block_on(store.erase()).unwrap();
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(None));
}

// Regression (t-415): a corrupt networks record is removed without the language.
#[test]
fn store_corrupt_networks_removed_keeps_language() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save_language(Language::En)).unwrap();
    put_raw(&mut store, NETWORKS_KEY, &[0xFF, 0xFF, 0xFF]);
    assert_that!(block_on(store.load()).err()).is_equal_to(Some(StoreError::Corrupt));
    assert_that!(block_on(store.remove_networks())).is_equal_to(Ok(()));
    assert_that!(block_on(store.load()).unwrap().len()).is_equal_to(0);
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(Some(Language::En)));
}

// Regression (t-415): a power cut during a language write leaves the networks
// intact and the language old or new (never corrupt or absent).
#[test]
fn store_power_loss_during_language_write_keeps_networks() {
    let saved = list("net", 4);
    let prepare = |fills: usize| {
        let mut store = open(FaultFlash::new(2), 2);
        block_on(store.save(&saved)).unwrap();
        for _ in 0..fills {
            block_on(store.save_language(Language::Fr)).unwrap();
        }
        store
    };
    for fills in [1, 7, 8, 9, 15] {
        let mut probe = prepare(fills).into_flash();
        probe.reset_ops();
        let mut store = open(probe, 2);
        block_on(store.save_language(Language::En)).unwrap();
        let total = store.into_flash().ops();
        assert_that!(total > 0).is_true();
        for n in 0..=total {
            let mut flash = prepare(fills).into_flash();
            flash.fail_after(n);
            let mut store = open(flash, 2);
            let outcome = block_on(store.save_language(Language::En));
            let mut flash = store.into_flash();
            flash.heal();
            let mut reopened = open(flash, 2);
            assert_that!(snapshot(&block_on(reopened.load()).unwrap()))
                .is_equal_to(snapshot(&saved));
            let language = block_on(reopened.load_language());
            let ok = language == Ok(Some(Language::Fr)) || language == Ok(Some(Language::En));
            assert_that!(ok).is_true();
            if n == total {
                assert_that!(outcome).is_equal_to(Ok(()));
                assert_that!(language).is_equal_to(Ok(Some(Language::En)));
            }
        }
    }
}

#[path = "store_wifi_on_tests.rs"]
mod wifi_on_tests;
