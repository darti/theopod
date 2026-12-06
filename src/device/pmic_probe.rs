//! ADR-0035's board checks over serial (feature `pmic-probe`, t-238).
//!
//! `just pmic-probe <mode>` builds the probe with `THEO_PMIC_PROBE=<mode>`
//! ([`ProbeMode`]), flashes it and records a host-timestamped passive log;
//! the procedure is in ADR-0035 ("Board checks"). The probe replaces the
//! app at the end of `Board::init`, after its bring-up (panel, touch, IMU,
//! SD identification): no UI, storage, network or input task runs, so
//! nothing else touches the PMIC or the RTC.
//!
//! - [`snapshot`]: the first I2C reads after the bus comes up, before
//!   anything writes the PMIC, the RTC or the expander: the eFuse defaults
//!   and any press latched during deep sleep (checks 1, 3, 8).
//! - [`run`]: logs the snapshot, then watches `0x49` and EXIO4/EXIO5 at
//!   10 Hz without clearing them (check 2), logs a heartbeat with the RTC
//!   time and the battery (checks 5, 8), and sleeps on BOOT: a short press
//!   logs the report again, a hold of 1 s or more stops into deep sleep
//!   with a 60 s timer standing for an alarm (check 7). In `sleep` mode it
//!   runs timed sleeps of 60 s, 10 min and 1 h against the RTC (checks 6,
//!   7); in `set-rtc` mode it first sets the RTC and an alarm (check 5).
//!
//! The sleep in progress is kept in RTC_CNTL STORE0 ([`SleepRecord`]), which
//! deep sleep keeps; `sleep-check` uses it too, so the two features exclude
//! each other.

use core::{fmt::Debug, future::Future};

use embassy_time::{Delay, Duration, Instant, Timer, with_timeout};
use embedded_hal_async::i2c::I2c as _;
use esp_hal::{
    peripherals::LPWR,
    rtc_cntl::{WakeupReason, WakeupSource},
    system::wakeup_cause,
};
use theo_drivers::{
    Axp2101, DateTime, Pcf85063a, RtcAlarm, axp2101,
    pmic_probe::{
        KeyWatch, KeyWatchAction, ProbeMode, SLEEP_STAGES_S, STOP_SLEEP_S, SleepRecord,
        measure_sleep, next_stage,
    },
};

use super::{
    Button, DeepSleep, Display, Expander, I2cBus, I2cDevice, Imu, TCA9554_ADDRESS, Touch, Watchdog,
    restart::log_start_cause,
};

#[cfg(feature = "sleep-check")]
compile_error!("pmic-probe and sleep-check (or sd-check) both use RTC_CNTL STORE0");
#[cfg(feature = "audio-bench")]
compile_error!("pmic-probe replaces the app; audio-bench is another app");

const MODE: ProbeMode = match ProbeMode::parse(option_env!("THEO_PMIC_PROBE")) {
    Some(mode) => mode,
    None => panic!("THEO_PMIC_PROBE must be watch, set-rtc or sleep"),
};
/// Unix time `set-rtc` writes to the RTC: the build host's clock, set by
/// `just pmic-probe set-rtc`.
const SET_RTC_TIME: Option<u32> = parse_u32(option_env!("THEO_PMIC_PROBE_TIME"));
const _: () = assert!(
    !matches!(MODE, ProbeMode::SetRtc) || SET_RTC_TIME.is_some(),
    "set-rtc needs THEO_PMIC_PROBE_TIME, Unix seconds"
);

/// Registers read at boot, raw, with their names for the log.
const AXP_REGISTERS: [(u8, &str); 15] = [
    (0x00, "status 1"),
    (0x01, "status 2"),
    (0x18, "gauge enable"),
    (0x20, "power-on cause"),
    (0x21, "power-off cause"),
    (0x22, "PWROFF_EN"),
    (0x27, "key levels"),
    (0x30, "ADC enable"),
    (0x34, "vbat high"),
    (0x35, "vbat low"),
    (0x41, "IRQ enable 1"),
    (0x48, "IRQ status 0"),
    (0x49, "IRQ status 1"),
    (0x4A, "IRQ status 2"),
    (0xA4, "battery percent"),
];
const AXP_IRQ_STATUS1: u8 = 0x49;
/// PCF85063A `Control_1` to `Timer_mode`.
const RTC_REGISTERS: usize = 0x12;
/// TCA9554 input port register.
const TCA9554_INPUT: u8 = 0x00;

/// Bound on one I2C access or lock (ADR-0009).
const I2C_TIMEOUT: Duration = Duration::from_millis(100);
/// Bound on the panel sleep-in, which settles 120 ms (as `main.rs`).
const PANEL_SLEEP_TIMEOUT: Duration = Duration::from_millis(500);
/// Poll period of `0x49`, the expander and BOOT: about 10 Hz (ADR-0035).
const POLL: Duration = Duration::from_millis(100);
const HEARTBEAT: Duration = Duration::from_secs(10);
/// The USB serial port is back this long after a wake (t-67).
const REPORT_AFTER: Duration = Duration::from_millis(500);
/// A BOOT press at least this long stops into deep sleep.
const STOP_HOLD: Duration = Duration::from_secs(1);
/// In `sleep` mode, time to cancel the next sleep with BOOT.
const SLEEP_WINDOW: Duration = Duration::from_secs(5);
/// Lets the last log lines out of the USB serial port before a sleep.
const LOG_DRAIN: Duration = Duration::from_millis(200);

/// What [`snapshot`] read at boot.
pub(super) struct Probe {
    i2c: &'static I2cBus,
    uptime_ms: u64,
    axp: [Option<u8>; AXP_REGISTERS.len()],
    rtc: Option<[u8; RTC_REGISTERS]>,
    rtc_time: Option<DateTime>,
    levels: Option<u8>,
    wake: WakeupReason,
    record: Option<SleepRecord>,
}

/// Reads the PMIC, the RTC and the expander before anything writes them.
///
/// Call it first thing after the I2C bus comes up.
pub(super) async fn snapshot(i2c: &'static I2cBus) -> Probe {
    let mut axp = [None; AXP_REGISTERS.len()];
    for (slot, (register, _)) in axp.iter_mut().zip(AXP_REGISTERS) {
        let mut value = [0];
        *slot = read_raw(i2c, axp2101::ADDRESS, register, &mut value)
            .await
            .then_some(value[0]);
    }
    let mut rtc = [0; RTC_REGISTERS];
    let rtc = read_raw(i2c, theo_drivers::pcf85063a::ADDRESS, 0, &mut rtc)
        .await
        .then_some(rtc);
    let rtc_time = rtc_time(i2c).await;
    let mut levels = [0];
    let levels = read_raw(i2c, TCA9554_ADDRESS, TCA9554_INPUT, &mut levels)
        .await
        .then_some(levels[0]);
    Probe {
        i2c,
        uptime_ms: Instant::now().as_millis(),
        axp,
        rtc,
        rtc_time,
        levels,
        wake: wakeup_cause(),
        record: SleepRecord::decode(LPWR::regs().store0().read().data().bits()),
    }
}

/// The board parts the probe parks before a deep sleep.
pub(super) struct Parts {
    pub display: Display,
    pub button: Button,
    pub deep_sleep: DeepSleep,
    pub touch: Touch,
    pub imu: Option<Imu>,
    pub expander: &'static Expander,
    pub watchdog: Watchdog,
}

/// Runs the probe in place of the app; never returns.
pub(super) async fn run(probe: Probe, mut parts: Parts) -> ! {
    wait_fed(&mut parts.watchdog, REPORT_AFTER).await;
    log_start_cause();
    log::info!("pmic-probe: mode {MODE:?}");
    log_snapshot(&probe);
    enable_reads(probe.i2c).await;
    log_decoded(probe.i2c).await;
    clear_boot_presses(&probe).await;
    let next = after_wake(&probe).await;
    // Only on the start after the flash: a wake keeps the RTC running.
    if let (ProbeMode::SetRtc, Some(time), true) = (MODE, SET_RTC_TIME, probe.wake.is_empty()) {
        set_rtc(probe.i2c, time).await;
    }
    if let Some(index) = next {
        log::info!(
            "pmic-probe: sleep stage {index} ({} s) in {} s; press BOOT to cancel the series",
            SLEEP_STAGES_S[usize::from(index)],
            SLEEP_WINDOW.as_secs()
        );
        if pressed_within(&mut parts, SLEEP_WINDOW).await {
            log::info!("pmic-probe: sleep series cancelled by BOOT");
            write_record(SleepRecord::Done);
        } else {
            sleep(
                probe.i2c,
                parts,
                SLEEP_STAGES_S[usize::from(index)],
                |start| SleepRecord::Stage { index, start },
            )
            .await;
        }
    }
    watch(&probe, parts).await
}

/// Watches the key and BOOT, logging a heartbeat, until a BOOT stop.
async fn watch(probe: &Probe, mut parts: Parts) -> ! {
    log::info!(
        "pmic-probe: watching 0x49 and EXIO4/EXIO5 (not cleared; cleared after {} s quiet); \
         BOOT short press: report, hold >= 1 s: stop with a {STOP_SLEEP_S} s timer",
        theo_drivers::pmic_probe::KEY_QUIET_MS / 1000
    );
    let mut key = KeyWatch::default();
    let mut heartbeat = Instant::now();
    let mut pressed_at = None;
    loop {
        parts.watchdog.feed();
        let now = Instant::now();
        let status = read_register(probe.i2c, axp2101::ADDRESS, AXP_IRQ_STATUS1).await;
        let levels = expander_levels(parts.expander).await;
        match status.map(|status| key.observe(now.as_millis(), status, levels)) {
            Some(KeyWatchAction::Changed) => log_key("changed", status, levels),
            Some(KeyWatchAction::ClearDue) => {
                let press = bounded(Axp2101::new(I2cDevice::new(probe.i2c)).poll_power_key()).await;
                let after = read_register(probe.i2c, axp2101::ADDRESS, AXP_IRQ_STATUS1).await;
                log::info!("pmic-probe: quiet, cleared {press:?}");
                log_key("after clear", after, levels);
            }
            Some(KeyWatchAction::Quiet) => {}
            None => log::warn!("pmic-probe: 0x49 read failed"),
        }
        if now.duration_since(heartbeat) >= HEARTBEAT {
            heartbeat = now;
            log_heartbeat(probe.i2c).await;
        }
        match (parts.button.sync_state(), pressed_at) {
            (Ok(true), None) => pressed_at = Some(now),
            (Ok(false), Some(start)) => {
                pressed_at = None;
                if now.duration_since(start) >= STOP_HOLD {
                    log::info!("pmic-probe: BOOT stop, as with an alarm armed");
                    sleep(probe.i2c, parts, STOP_SLEEP_S, |start| SleepRecord::Stop {
                        start,
                    })
                    .await;
                }
                log_snapshot(probe);
                log_decoded(probe.i2c).await;
            }
            (Ok(_), _) => {}
            (Err(never), _) => match never {},
        }
        Timer::at(now + POLL).await;
    }
}

/// Logs the boot reads, raw.
fn log_snapshot(probe: &Probe) {
    log::info!(
        "pmic-probe: boot snapshot at {} ms, wake {:?}, record {:?}",
        probe.uptime_ms,
        probe.wake,
        probe.record
    );
    for ((register, name), value) in AXP_REGISTERS.iter().zip(probe.axp) {
        log::info!("pmic-probe: boot AXP {register:#04x} {name}: {value:02x?}");
    }
    log::info!("pmic-probe: boot RTC 0x00..0x11: {:02x?}", probe.rtc);
    log::info!("pmic-probe: boot RTC time {:?}", probe.rtc_time);
    log::info!("pmic-probe: boot TCA9554 inputs {:02x?}", probe.levels);
}

/// Logs the PMIC and RTC as the drivers decode them now.
async fn log_decoded(i2c: &'static I2cBus) {
    let mut pmic = Axp2101::new(I2cDevice::new(i2c));
    log::info!(
        "pmic-probe: power-off {:?}, key levels {:?}",
        bounded(pmic.power_off_config()).await,
        bounded(pmic.key_levels()).await
    );
    log::info!(
        "pmic-probe: power-on cause {:?}, power-off cause {:?}",
        bounded(pmic.power_on_cause()).await,
        bounded(pmic.power_off_cause()).await
    );
    let mut rtc = Pcf85063a::new(I2cDevice::new(i2c));
    log::info!(
        "pmic-probe: RTC alarm {:?}, alarm fired {:?}",
        bounded(rtc.alarm()).await,
        bounded(rtc.alarm_fired()).await
    );
    log_heartbeat(i2c).await;
}

/// Logs the RTC time and the battery.
async fn log_heartbeat(i2c: &'static I2cBus) {
    let time = rtc_time(i2c).await;
    let mut pmic = Axp2101::new(I2cDevice::new(i2c));
    log::info!(
        "pmic-probe: uptime {} ms, RTC {:?} (unix {:?}), {:?}, vbat {:?} mV, gauge {:?} %",
        Instant::now().as_millis(),
        time,
        time.map(DateTime::unix),
        bounded(pmic.status()).await,
        bounded(pmic.battery_voltage_mv()).await,
        bounded(pmic.battery_percent()).await
    );
}

fn log_key(what: &str, status: Option<u8>, levels: Option<u8>) {
    let bit = |mask: u8| status.map(|status| status & mask != 0);
    let pin = |pin: u8| levels.map(|levels| (levels >> pin) & 1);
    log::info!(
        "pmic-probe: key {what} at {} ms: 0x49 {status:02x?} (short {:?}, long {:?}), \
         EXIO3 {:?} EXIO4 {:?} EXIO5 {:?}",
        Instant::now().as_millis(),
        bit(1 << 3),
        bit(1 << 2),
        pin(3),
        pin(4),
        pin(5)
    );
}

/// Enables the key IRQs and the battery ADC and gauge, after the snapshot
/// logged their defaults: checks 2, 3 and 8 then read something even if
/// check 1 fails.
async fn enable_reads(i2c: &'static I2cBus) {
    let mut pmic = Axp2101::new(I2cDevice::new(i2c));
    let irqs = bounded(pmic.enable_power_key_irqs()).await;
    let battery = bounded(pmic.enable_battery_measurement()).await;
    log::info!("pmic-probe: enabled key IRQs {irqs:?}, battery ADC and gauge {battery:?}");
}

/// Clears the presses latched before the boot, and shows they are gone.
async fn clear_boot_presses(probe: &Probe) {
    let press = bounded(Axp2101::new(I2cDevice::new(probe.i2c)).clear_power_key()).await;
    let after = read_register(probe.i2c, axp2101::ADDRESS, AXP_IRQ_STATUS1).await;
    log::info!("pmic-probe: boot clear {press:?}, 0x49 now {after:02x?}");
}

/// Measures the sleep the chip woke from; returns the stage to run next.
async fn after_wake(probe: &Probe) -> Option<u8> {
    let timer = probe.wake.contains(WakeupSource::Timer);
    if let Some(record @ (SleepRecord::Stage { .. } | SleepRecord::Stop { .. })) = probe.record {
        write_record(SleepRecord::Done);
        if probe.wake.is_empty() {
            // A reset or power-on, not a wake: the record is stale, and a
            // sleep build starts its series again (BOOT cancels it).
            log::warn!("pmic-probe: {record:?} ended by a reset, not a wake");
            return (MODE == ProbeMode::Sleep).then_some(0);
        }
        match (record.requested_s(), probe.rtc_time) {
            (Some(requested), Some(now)) => {
                let start = match record {
                    SleepRecord::Stage { start, .. } | SleepRecord::Stop { start } => start,
                    SleepRecord::Done => 0,
                };
                log::info!(
                    "pmic-probe: woke from {record:?} by {:?}: {:?}; boot snapshot at {} ms",
                    probe.wake,
                    measure_sleep(requested, start, now.unix()),
                    probe.uptime_ms
                );
            }
            _ => log::warn!("pmic-probe: woke from {record:?}, RTC unreadable"),
        }
        if matches!(record, SleepRecord::Stop { .. }) && timer {
            log::info!("pmic-probe: timer wake after a stop: the alarm would ring now");
        }
        return match record {
            SleepRecord::Stage { index, .. } if timer => next_stage(index),
            SleepRecord::Stage { .. } => {
                log::info!("pmic-probe: stage ended by BOOT, series over");
                None
            }
            _ => None,
        };
    }
    (MODE == ProbeMode::Sleep && probe.wake.is_empty()).then_some(0)
}

/// Sets the RTC to `unix` and an alarm one day later, then reads them back.
async fn set_rtc(i2c: &'static I2cBus, unix: u32) {
    let (Some(time), Some(alarm_at)) = (
        DateTime::from_unix(unix),
        DateTime::from_unix(unix.saturating_add(86_400)),
    ) else {
        log::error!("pmic-probe: {unix} is not an RTC time");
        return;
    };
    let alarm = RtcAlarm::at(
        alarm_at.day(),
        alarm_at.hour(),
        alarm_at.minute(),
        alarm_at.second(),
    );
    let mut rtc = Pcf85063a::new(I2cDevice::new(i2c));
    log::info!(
        "pmic-probe: set RTC to {time:?}: {:?}; alarm {alarm:?}: {:?}",
        bounded(rtc.set_time(time)).await,
        bounded(rtc.set_alarm(alarm)).await
    );
    log::info!(
        "pmic-probe: RTC now {:?}, alarm {:?}; flash `just pmic-probe watch` next",
        rtc_time(i2c).await,
        bounded(rtc.alarm()).await
    );
}

/// Whether BOOT is pressed within `window`, feeding the watchdog.
async fn pressed_within(parts: &mut Parts, window: Duration) -> bool {
    let end = Instant::now() + window;
    while Instant::now() < end {
        parts.watchdog.feed();
        match parts.button.sync_state() {
            Ok(true) => return true,
            Ok(false) => {}
            Err(never) => match never {},
        }
        Timer::after(POLL).await;
    }
    false
}

/// Parks the board and sleeps `seconds` or until BOOT; never returns.
///
/// Starts on an RTC second edge, so the RTC's whole seconds measure the
/// sleep to about a second. Records the sleep in STORE0 first.
async fn sleep(
    i2c: &'static I2cBus,
    mut parts: Parts,
    seconds: u32,
    record: impl FnOnce(u32) -> SleepRecord,
) -> ! {
    // Sleeping with BOOT down would wake at once.
    while matches!(parts.button.sync_state(), Ok(true)) {
        parts.watchdog.feed();
        Timer::after(POLL).await;
    }
    parts.watchdog.feed();
    let start = rtc_second_edge(i2c).await;
    if start.is_none() {
        log::warn!("pmic-probe: no RTC second edge; this sleep measures nothing");
    }
    let record = record(start.map_or(0, DateTime::unix));
    write_record(record);
    parts.watchdog.feed();
    log::info!("pmic-probe: {record:?} from RTC {start:?}: {seconds} s timer and BOOT");
    match with_timeout(PANEL_SLEEP_TIMEOUT, parts.display.sleep(&mut Delay)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::error!("pmic-probe: panel sleep-in failed: {error:?}"),
        Err(_) => log::error!("pmic-probe: panel sleep-in timed out"),
    }
    if bounded(parts.touch.park()).await.is_none() {
        log::error!("pmic-probe: touch and panel rails not parked");
    }
    if let Some(imu) = parts.imu.as_mut()
        && bounded(imu.power_down()).await.is_none()
    {
        log::error!("pmic-probe: IMU power-down failed");
    }
    Timer::after(LOG_DRAIN).await;
    let mut deep_sleep = parts.deep_sleep;
    deep_sleep.arm_timer(esp_hal::time::Duration::from_secs(u64::from(seconds)));
    parts.watchdog.disarm();
    let (pin, _) = parts.button.release();
    deep_sleep.enter(pin)
}

/// Waits for the RTC seconds to change, at most 1.5 s; the new time.
async fn rtc_second_edge(i2c: &'static I2cBus) -> Option<DateTime> {
    let first = rtc_time(i2c).await?;
    let end = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < end {
        Timer::after_millis(5).await;
        match rtc_time(i2c).await {
            Some(time) if time != first => return Some(time),
            Some(_) => {}
            None => return None,
        }
    }
    None
}

fn write_record(record: SleepRecord) {
    // SAFETY: STORE0 is a 32-bit scratch register, so any value is valid.
    // esp-hal 1.2 uses STORE1-4 and the ROM's wake stub STORE6-7; the only
    // other user, `sleep-check`, cannot be built with this feature.
    LPWR::regs()
        .store0()
        .write(|w| unsafe { w.bits(record.encode()) });
}

async fn rtc_time(i2c: &'static I2cBus) -> Option<DateTime> {
    bounded(Pcf85063a::new(I2cDevice::new(i2c)).time())
        .await
        .flatten()
}

async fn expander_levels(expander: &'static Expander) -> Option<u8> {
    let mut expander = with_timeout(I2C_TIMEOUT, expander.lock()).await.ok()?;
    bounded(expander.read_inputs()).await
}

async fn read_register(i2c: &'static I2cBus, address: u8, register: u8) -> Option<u8> {
    let mut value = [0];
    read_raw(i2c, address, register, &mut value)
        .await
        .then_some(value[0])
}

/// Reads `out.len()` registers from `first`, in one bounded transfer.
async fn read_raw(i2c: &'static I2cBus, address: u8, first: u8, out: &mut [u8]) -> bool {
    bounded(I2cDevice::new(i2c).write_read(address, &[first], out))
        .await
        .is_some()
}

/// Runs `access` within [`I2C_TIMEOUT`]; `None` on an error or a timeout.
async fn bounded<T, E: Debug>(access: impl Future<Output = Result<T, E>>) -> Option<T> {
    match with_timeout(I2C_TIMEOUT, access).await {
        Ok(Ok(value)) => Some(value),
        Ok(Err(error)) => {
            log::warn!("pmic-probe: I2C access failed: {error:?}");
            None
        }
        Err(_) => {
            log::warn!("pmic-probe: I2C access timed out");
            None
        }
    }
}

async fn wait_fed(watchdog: &mut Watchdog, duration: Duration) {
    let end = Instant::now() + duration;
    while Instant::now() < end {
        watchdog.feed();
        Timer::after(POLL).await;
    }
}

/// Parses decimal Unix seconds at build time.
const fn parse_u32(value: Option<&str>) -> Option<u32> {
    let Some(value) = value else { return None };
    let digits = value.as_bytes();
    if digits.is_empty() {
        return None;
    }
    let mut result: u32 = 0;
    let mut i = 0;
    while i < digits.len() {
        let digit = digits[i];
        if !digit.is_ascii_digit() {
            return None;
        }
        let Some(shifted) = result.checked_mul(10) else {
            return None;
        };
        let Some(sum) = shifted.checked_add((digit - b'0') as u32) else {
            return None;
        };
        result = sum;
        i += 1;
    }
    Some(result)
}
