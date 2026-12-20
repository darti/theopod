//! Wi-Fi diagnostics for t-453 (features `wifi-wait-watch`, `wifi-scan-stress`).
//!
//! `wifi-wait-watch` logs every forever wait of the radio blob that lasts
//! over a second, with the blob's return address (resolve it with `xtensa-esp32s3-elf-addr2line` on the ELF).
//! `wifi-scan-stress` drops the link every [`STRESS_TICKS`] housekeeping
//! periods so the session rescans, as after the router's inactivity
//! disconnect, many times an hour instead of once every five minutes.
//! Every [`STRESS_RESTART_DROPS`]th drop restarts the radio instead.

/// Housekeeping periods (5 s) between two forced drops.
#[cfg(feature = "wifi-scan-stress")]
pub(super) const STRESS_TICKS: u8 = 4;

/// Every this many forced drops, the last one restarts the radio instead.
#[cfg(feature = "wifi-scan-stress")]
pub(super) const STRESS_RESTART_DROPS: u8 = 3;

/// Installs the wait hook; a no-op without `wifi-wait-watch`.
pub(super) fn install() {
    #[cfg(feature = "wifi-wait-watch")]
    esp_radio::wait_watch::set_hook(report, mark);
}

#[cfg(feature = "wifi-wait-watch")]
fn report(kind: &'static str, object: usize, caller: usize, waited_ms: u32, done: bool) {
    // `a0` keeps the call's window size in its top two bits.
    let pc = (caller & 0x3fff_ffff) | 0x4000_0000;
    let core = esp_hal::system::Cpu::current() as u8;
    if done {
        log::warn!(
            "wait-watch: {kind} {object:#x} from {pc:#010x} core{core} done after {waited_ms} ms"
        );
    } else {
        log::warn!(
            "wait-watch: {kind} {object:#x} from {pc:#010x} core{core} waiting {waited_ms} ms"
        );
    }
}

#[cfg(feature = "wifi-wait-watch")]
fn mark(label: &'static str, value: i32) {
    let core = esp_hal::system::Cpu::current() as u8;
    log::info!("wait-watch: {label} {value} core{core}");
}
