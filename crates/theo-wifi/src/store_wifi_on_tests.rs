//! The Wi-Fi on/off record (t-493).

use super::*;

#[test]
fn store_wifi_on_absent_is_none() {
    let mut store = open(FaultFlash::new(2), 2);
    assert_that!(block_on(store.load_wifi_on())).is_equal_to(Ok(None));
}

#[test]
fn store_wifi_on_survives_reboot_and_keeps_the_rest() {
    let saved = list("net", 3);
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save(&saved)).unwrap();
    block_on(store.save_language(Language::En)).unwrap();
    for on in [false, true, false] {
        block_on(store.save_wifi_on(on)).unwrap();
        store = open(store.into_flash(), 2);
        assert_that!(block_on(store.load_wifi_on())).is_equal_to(Ok(Some(on)));
    }
    assert_that!(snapshot(&block_on(store.load()).unwrap())).is_equal_to(snapshot(&saved));
    assert_that!(block_on(store.load_language())).is_equal_to(Ok(Some(Language::En)));
}

#[test]
fn store_wifi_on_survives_page_migration() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save_wifi_on(false)).unwrap();
    for i in 0..80 {
        block_on(store.save(&list(&format!("n{i}"), 1 + i % 5))).unwrap();
    }
    assert_that!(block_on(store.load_wifi_on())).is_equal_to(Ok(Some(false)));
}

#[test]
fn store_wifi_on_invalid_record_is_corrupt() {
    for bytes in [&[7, 0][..], &[WIFI_ON_VERSION, 2], &[WIFI_ON_VERSION]] {
        let mut store = open(FaultFlash::new(2), 2);
        put_raw(&mut store, WIFI_ON_KEY, bytes);
        assert_that!(block_on(store.load_wifi_on())).is_equal_to(Err(StoreError::Corrupt));
    }
}

#[test]
fn store_erase_clears_wifi_on() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save_wifi_on(false)).unwrap();
    block_on(store.erase()).unwrap();
    assert_that!(block_on(store.load_wifi_on())).is_equal_to(Ok(None));
}

/// The firmware's sleep budget (`settings::FLUSH_BUDGET`) allows one sector
/// erase for both small records.
#[test]
fn store_language_then_wifi_on_erase_at_most_one_page() {
    let mut store = open(FaultFlash::new(2), 2);
    block_on(store.save(&list("net", 5))).unwrap();
    let mut erased = false;
    for i in 0..1_500 {
        let mut flash = store.into_flash();
        flash.reset_erases();
        store = open(flash, 2);
        let on = i % 2 == 0;
        let language = if on { Language::En } else { Language::Fr };
        block_on(store.save_language(language)).unwrap();
        block_on(store.save_wifi_on(on)).unwrap();
        let flash = store.into_flash();
        assert_that!(flash.erases() <= 1)
            .named(&format!("pair {i}"))
            .is_true();
        erased |= flash.erases() == 1;
        store = open(flash, 2);
    }
    assert_that!(erased).is_true();
}
