use embedded_hal_async::i2c::{ErrorKind, NoAcknowledgeSource};
use speculoos::prelude::*;

use crate::{
    axp2101::{
        ADDRESS, Axp2101, BatteryState, ChargerState, CurrentDirection, Error, IrqLevel, KeyLevels,
        OffLevel, OnLevel, PowerKeyPress, PowerOffCause, PowerOffConfig, PowerOnCause, PowerStatus,
    },
    test_support::{FakeAxp2101, block_on},
};

const STATUS1: u8 = 0x00;
const STATUS2: u8 = 0x01;
const GAUGE_ENABLE: u8 = 0x18;
const PWRON_STATUS: u8 = 0x20;
const PWROFF_STATUS: u8 = 0x21;
const PWROFF_EN: u8 = 0x22;
const LEVELS: u8 = 0x27;
const ADC_ENABLE: u8 = 0x30;
const VBAT_HIGH: u8 = 0x34;
const VBAT_LOW: u8 = 0x35;
const INTEN1: u8 = 0x41;
const INTSTS1: u8 = 0x49;
const PERCENT: u8 = 0xA4;

/// A named boolean accessor of a decoded register.
type Accessor<T> = (&'static str, fn(T) -> bool);

fn pmic(fake: FakeAxp2101) -> Axp2101<FakeAxp2101> {
    Axp2101::new(fake)
}

fn fake() -> FakeAxp2101 {
    FakeAxp2101::new(ADDRESS)
}

#[test]
fn address_is_0x34() {
    assert_that!(ADDRESS).is_equal_to(0x34);
}

#[test]
fn poll_power_key_status_bits_classify_press() {
    let cases = [
        (0x00, None),
        (0x08, Some(PowerKeyPress::Short)),
        (0x04, Some(PowerKeyPress::Long)),
        // Both bits count as a long press (ADR-0035).
        (0x0C, Some(PowerKeyPress::Long)),
        (0x03, None),
    ];
    for (status, expected) in cases {
        let mut fake = fake();
        fake.set(INTSTS1, status);
        let mut pmic = pmic(fake);

        let press = block_on(pmic.poll_power_key());

        assert_that!(press)
            .named(&format!("{status:#04x}"))
            .is_equal_to(Ok(expected));
    }
}

#[test]
fn poll_power_key_press_clears_only_key_bits_read() {
    for (status, cleared) in [(0x08, 0x08), (0x04, 0x04), (0x0C, 0x0C), (0x0B, 0x08)] {
        let mut fake = fake();
        fake.set(INTSTS1, status);
        let mut pmic = pmic(fake);

        block_on(pmic.poll_power_key()).unwrap();

        let fake = pmic.release();
        let name = format!("{status:#04x}");
        assert_that!(fake.writes)
            .named(&name)
            .is_equal_to(vec![(INTSTS1, cleared)]);
        // Edge bits are not the driver's to clear.
        assert_that!(fake.register(INTSTS1))
            .named(&name)
            .is_equal_to(status & 0x03);
    }
}

#[test]
fn poll_power_key_no_press_writes_nothing() {
    let mut fake = fake();
    fake.set(INTSTS1, 0x03);
    let mut pmic = pmic(fake);

    block_on(pmic.poll_power_key()).unwrap();

    assert_that!(pmic.release().writes).is_empty();
}

#[test]
fn poll_power_key_press_latched_after_read_survives_for_next_poll() {
    let mut fake = fake();
    fake.set(INTSTS1, 0x08);
    fake.latch_after_read = 0x04;
    let mut pmic = pmic(fake);

    let first = block_on(pmic.poll_power_key());
    let second = block_on(pmic.poll_power_key());

    assert_that!(first).is_equal_to(Ok(Some(PowerKeyPress::Short)));
    assert_that!(second).is_equal_to(Ok(Some(PowerKeyPress::Long)));
    assert_that!(pmic.release().register(INTSTS1)).is_equal_to(0x00);
}

#[test]
fn poll_power_key_failed_clear_returns_bus_error() {
    let mut fake = fake();
    fake.set(INTSTS1, 0x08);
    let mut pmic = Axp2101::new(FailingWrites(fake));

    let press = block_on(pmic.poll_power_key());

    assert_that!(press).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
}

#[test]
fn poll_power_key_after_failed_clear_reports_press_again() {
    let mut fake = fake();
    fake.set(INTSTS1, 0x08);
    let mut pmic = Axp2101::new(FailingWrites(fake));
    let _ = block_on(pmic.poll_power_key());
    let mut pmic = Axp2101::new(pmic.release().0);

    let press = block_on(pmic.poll_power_key());

    assert_that!(press).is_equal_to(Ok(Some(PowerKeyPress::Short)));
}

#[test]
fn poll_power_key_bus_failure_returns_bus_error() {
    let mut fake = fake();
    fake.failing = true;
    let mut pmic = pmic(fake);

    let press = block_on(pmic.poll_power_key());

    assert_that!(press).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
}

#[test]
fn poll_power_key_wrong_address_returns_bus_error() {
    let mut pmic = pmic(FakeAxp2101::new(0x35));

    let press = block_on(pmic.poll_power_key());

    assert_that!(press).is_equal_to(Err(Error::Bus(ErrorKind::NoAcknowledge(
        NoAcknowledgeSource::Address,
    ))));
}

#[test]
fn clear_power_key_clears_latched_key_bits_only() {
    let mut fake = fake();
    fake.set(INTSTS1, 0x0D);
    let mut pmic = pmic(fake);

    let result = block_on(pmic.clear_power_key());

    assert_that!(result).is_ok();
    let fake = pmic.release();
    assert_that!(fake.writes).is_equal_to(vec![(INTSTS1, 0x0C)]);
    assert_that!(fake.register(INTSTS1)).is_equal_to(0x01);
}

#[test]
fn enable_power_key_irqs_sets_short_and_long_keeping_others() {
    // Neither, only the short, only the long bit set.
    for (raw, written) in [(0x81, 0x8D), (0x08, 0x0C), (0x04, 0x0C)] {
        let mut fake = fake();
        fake.set(INTEN1, raw);
        let mut pmic = pmic(fake);

        let result = block_on(pmic.enable_power_key_irqs());

        let name = format!("{raw:#04x}");
        assert_that!(result).named(&name).is_ok();
        assert_that!(pmic.release().writes)
            .named(&name)
            .is_equal_to(vec![(INTEN1, written)]);
    }
}

#[test]
fn enable_power_key_irqs_already_enabled_writes_nothing() {
    let mut fake = fake();
    fake.set(INTEN1, 0x0C);
    let mut pmic = pmic(fake);

    block_on(pmic.enable_power_key_irqs()).unwrap();

    assert_that!(pmic.release().writes).is_empty();
}

#[test]
fn key_levels_decodes_register() {
    let cases = [
        (0x00, IrqLevel::Ms1000, OffLevel::Ms4000, OnLevel::Ms128),
        (0x15, IrqLevel::Ms1500, OffLevel::Ms6000, OnLevel::Ms512),
        (0x2A, IrqLevel::Ms2000, OffLevel::Ms8000, OnLevel::Ms1000),
        (0xFF, IrqLevel::Ms2500, OffLevel::Ms10000, OnLevel::Ms2000),
    ];
    for (raw, irq, off, on) in cases {
        let mut fake = fake();
        fake.set(LEVELS, raw);
        let mut pmic = pmic(fake);

        let levels = block_on(pmic.key_levels());

        assert_that!(levels)
            .named(&format!("{raw:#04x}"))
            .is_equal_to(Ok(KeyLevels { irq, off, on }));
    }
}

#[test]
fn level_ms_matches_name() {
    let irq = [
        IrqLevel::Ms1000,
        IrqLevel::Ms1500,
        IrqLevel::Ms2000,
        IrqLevel::Ms2500,
    ]
    .map(IrqLevel::ms);
    let off = [
        OffLevel::Ms4000,
        OffLevel::Ms6000,
        OffLevel::Ms8000,
        OffLevel::Ms10000,
    ]
    .map(OffLevel::ms);
    let on = [
        OnLevel::Ms128,
        OnLevel::Ms512,
        OnLevel::Ms1000,
        OnLevel::Ms2000,
    ]
    .map(OnLevel::ms);

    assert_that!(irq).is_equal_to([1_000, 1_500, 2_000, 2_500]);
    assert_that!(off).is_equal_to([4_000, 6_000, 8_000, 10_000]);
    assert_that!(on).is_equal_to([128, 512, 1_000, 2_000]);
}

#[test]
fn set_key_levels_encodes_every_irq_and_off_level() {
    let irqs = [
        IrqLevel::Ms1000,
        IrqLevel::Ms1500,
        IrqLevel::Ms2000,
        IrqLevel::Ms2500,
    ];
    let offs = [
        OffLevel::Ms4000,
        OffLevel::Ms6000,
        OffLevel::Ms8000,
        OffLevel::Ms10000,
    ];
    for (irq_bits, irq) in (0u8..).zip(irqs) {
        for (off_bits, off) in (0u8..).zip(offs) {
            let mut fake = fake();
            fake.set(LEVELS, 0x41);
            let mut pmic = pmic(fake);

            block_on(pmic.set_key_levels(irq, off)).unwrap();
            let levels = block_on(pmic.key_levels());

            let name = format!("{irq:?}/{off:?}");
            assert_that!(pmic.release().writes)
                .named(&name)
                .is_equal_to(vec![(LEVELS, 0x41 | irq_bits << 4 | off_bits << 2)]);
            assert_that!(levels).named(&name).is_equal_to(Ok(KeyLevels {
                irq,
                off,
                on: OnLevel::Ms512,
            }));
        }
    }
}

#[test]
fn set_key_levels_writes_irq_and_off_keeping_on_level_and_upper_bits() {
    let mut fake = fake();
    fake.set(LEVELS, 0xC6);
    let mut pmic = pmic(fake);

    let result = block_on(pmic.set_key_levels(IrqLevel::Ms2500, OffLevel::Ms10000));

    assert_that!(result).is_ok();
    assert_that!(pmic.release().writes).is_equal_to(vec![(LEVELS, 0xFE)]);
}

#[test]
fn set_key_levels_failed_read_writes_nothing() {
    let mut fake = fake();
    fake.failing_register = Some(LEVELS);
    let mut pmic = pmic(fake);

    let result = block_on(pmic.set_key_levels(IrqLevel::Ms1000, OffLevel::Ms4000));

    assert_that!(result).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
    assert_that!(pmic.release().writes).is_empty();
}

#[test]
fn power_off_config_decodes_enable_and_restart() {
    let cases = [
        (0x00, false, false),
        (0x02, true, false),
        (0x03, true, true),
        (0xF1, false, true),
    ];
    for (raw, enabled, restart) in cases {
        let mut fake = fake();
        fake.set(PWROFF_EN, raw);
        let mut pmic = pmic(fake);

        let config = block_on(pmic.power_off_config());

        assert_that!(config)
            .named(&format!("{raw:#04x}"))
            .is_equal_to(Ok(PowerOffConfig { enabled, restart }));
    }
}

#[test]
fn power_on_cause_decodes_each_source() {
    let accessors: [Accessor<PowerOnCause>; 6] = [
        ("power_key", PowerOnCause::power_key),
        ("irq_pin", PowerOnCause::irq_pin),
        ("vbus_inserted", PowerOnCause::vbus_inserted),
        ("battery_charged", PowerOnCause::battery_charged),
        ("battery_inserted", PowerOnCause::battery_inserted),
        ("en_mode", PowerOnCause::en_mode),
    ];
    for bit in 0..8 {
        let mut fake = fake();
        fake.set(PWRON_STATUS, 1 << bit);
        let mut pmic = pmic(fake);

        let cause = block_on(pmic.power_on_cause()).unwrap();

        assert_that!(cause.bits()).is_equal_to(1 << bit);
        for (index, (name, accessor)) in accessors.iter().enumerate() {
            assert_that!(accessor(cause))
                .named(&format!("bit {bit} {name}"))
                .is_equal_to(index == bit);
        }
    }
}

#[test]
fn power_off_cause_decodes_each_source() {
    let accessors: [Accessor<PowerOffCause>; 8] = [
        ("power_key_held", PowerOffCause::power_key_held),
        ("software", PowerOffCause::software),
        ("en_held_low", PowerOffCause::en_held_low),
        ("vsys_undervoltage", PowerOffCause::vsys_undervoltage),
        ("vbus_overvoltage", PowerOffCause::vbus_overvoltage),
        ("dcdc_undervoltage", PowerOffCause::dcdc_undervoltage),
        ("dcdc_overvoltage", PowerOffCause::dcdc_overvoltage),
        ("over_temperature", PowerOffCause::over_temperature),
    ];
    for bit in 0..8 {
        let mut fake = fake();
        fake.set(PWROFF_STATUS, 1 << bit);
        let mut pmic = pmic(fake);

        let cause = block_on(pmic.power_off_cause()).unwrap();

        assert_that!(cause.bits()).is_equal_to(1 << bit);
        for (index, (name, accessor)) in accessors.iter().enumerate() {
            assert_that!(accessor(cause))
                .named(&format!("bit {bit} {name}"))
                .is_equal_to(index == bit);
        }
    }
}

#[test]
fn status_decodes_every_charger_state_and_direction() {
    let states = [
        ChargerState::Trickle,
        ChargerState::PreCharge,
        ChargerState::ConstantCurrent,
        ChargerState::ConstantVoltage,
        ChargerState::Done,
        ChargerState::NotCharging,
        ChargerState::Reserved(6),
        ChargerState::Reserved(7),
    ];
    let directions = [
        CurrentDirection::Standby,
        CurrentDirection::Charging,
        CurrentDirection::Discharging,
        CurrentDirection::Reserved,
    ];
    for (direction_bits, current) in (0u8..).zip(directions) {
        for (state_bits, charger) in (0u8..).zip(states) {
            let status2 = direction_bits << 5 | state_bits;
            let mut fake = fake();
            fake.set(STATUS2, status2);
            let mut pmic = pmic(fake);

            let status = block_on(pmic.status());

            assert_that!(status)
                .named(&format!("{status2:#04x}"))
                .is_equal_to(Ok(PowerStatus {
                    vbus_good: false,
                    battery_present: false,
                    current,
                    charger,
                }));
        }
    }
}

#[test]
fn status_decodes_status_registers() {
    let cases = [
        // USB and battery, constant-current charge.
        (
            0x28,
            0x22,
            true,
            true,
            CurrentDirection::Charging,
            ChargerState::ConstantCurrent,
        ),
        // Battery only.
        (
            0x08,
            0x45,
            false,
            true,
            CurrentDirection::Discharging,
            ChargerState::NotCharging,
        ),
        // USB without battery.
        (
            0x20,
            0x00,
            true,
            false,
            CurrentDirection::Standby,
            ChargerState::Trickle,
        ),
        (
            0x28,
            0x04,
            true,
            true,
            CurrentDirection::Standby,
            ChargerState::Done,
        ),
        (
            0x00,
            0x67,
            false,
            false,
            CurrentDirection::Reserved,
            ChargerState::Reserved(7),
        ),
    ];
    for (status1, status2, vbus_good, battery_present, current, charger) in cases {
        let mut fake = fake();
        fake.set(STATUS1, status1);
        fake.set(STATUS2, status2);
        let mut pmic = pmic(fake);

        let status = block_on(pmic.status());

        assert_that!(status)
            .named(&format!("{status1:#04x}/{status2:#04x}"))
            .is_equal_to(Ok(PowerStatus {
                vbus_good,
                battery_present,
                current,
                charger,
            }));
    }
}

#[test]
fn battery_voltage_mv_combines_high_six_and_low_eight_bits() {
    // Bits 7:6 of the high byte are not part of the reading.
    for (high, low, mv) in [
        (0x00, 0x00, 0),
        (0x0F, 0xA0, 4_000),
        (0xD0, 0x68, 4_200),
        (0xFF, 0xFF, 0x3FFF),
    ] {
        let mut fake = fake();
        fake.set(VBAT_HIGH, high);
        fake.set(VBAT_LOW, low);
        let mut pmic = pmic(fake);

        let voltage = block_on(pmic.battery_voltage_mv());

        assert_that!(voltage)
            .named(&format!("{high:#04x}/{low:#04x}"))
            .is_equal_to(Ok(mv));
    }
}

#[test]
fn battery_voltage_mv_reads_high_low_high_once_stable() {
    let mut fake = fake();
    fake.set(VBAT_HIGH, 0x0F);
    fake.set(VBAT_LOW, 0xA0);
    let mut pmic = pmic(fake);

    block_on(pmic.battery_voltage_mv()).unwrap();

    assert_that!(pmic.release().reads).is_equal_to(vec![VBAT_HIGH, VBAT_LOW, VBAT_HIGH]);
}

#[test]
fn battery_voltage_mv_high_byte_changed_rereads_low_byte() {
    let mut pmic = Axp2101::new(RollingVoltage::new());

    let voltage = block_on(pmic.battery_voltage_mv());

    // First pair: 0x0F/0xFF; the ADC then moves to 0x10/0x00 = 4096 mV.
    assert_that!(voltage).is_equal_to(Ok(0x1000));
}

#[test]
fn battery_voltage_mv_high_byte_never_stable_stops_after_three_attempts() {
    let mut pmic = Axp2101::new(ClimbingVoltage(fake()));

    let voltage = block_on(pmic.battery_voltage_mv());

    assert_that!(voltage).is_ok();
    // High, then three low/high pairs.
    assert_that!(pmic.release().0.reads).has_length(7);
}

#[test]
fn battery_voltage_mv_bus_failure_returns_bus_error() {
    let mut fake = fake();
    fake.failing_register = Some(VBAT_LOW);
    let mut pmic = pmic(fake);

    let voltage = block_on(pmic.battery_voltage_mv());

    assert_that!(voltage).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
}

#[test]
fn battery_percent_reads_gauge() {
    let mut fake = fake();
    fake.set(PERCENT, 87);
    let mut pmic = pmic(fake);

    let percent = block_on(pmic.battery_percent());

    assert_that!(percent).is_equal_to(Ok(87));
}

/// STATUS1 with VBUS good (bit 5) and a battery present (bit 3).
const BATTERY_ON_USB: u8 = 0x28;
/// STATUS1 with a battery present and no VBUS.
const BATTERY_ONLY: u8 = 0x08;
/// STATUS1 with VBUS good and no battery.
const USB_ONLY: u8 = 0x20;

// Regression (t-272): the status bar showed a hard-coded 100 %, not
// charging; it now shows the gauge and USB power.
#[test]
fn battery_state_battery_on_usb_reports_gauge_and_usb_power() {
    let mut fake = fake();
    fake.set(STATUS1, BATTERY_ON_USB);
    fake.set(PERCENT, 65);
    let mut pmic = pmic(fake);

    let state = block_on(pmic.battery_state());

    assert_that!(state).is_equal_to(Ok(BatteryState {
        percent: Some(65),
        usb_power: true,
    }));
}

#[test]
fn battery_state_battery_only_reports_no_usb_power() {
    let mut fake = fake();
    fake.set(STATUS1, BATTERY_ONLY);
    fake.set(PERCENT, 12);
    let mut pmic = pmic(fake);

    let state = block_on(pmic.battery_state());

    assert_that!(state).is_equal_to(Ok(BatteryState {
        percent: Some(12),
        usb_power: false,
    }));
}

#[test]
fn battery_state_no_battery_skips_gauge() {
    let mut fake = fake();
    fake.set(STATUS1, USB_ONLY);
    fake.set(PERCENT, 41);
    let mut pmic = pmic(fake);

    let state = block_on(pmic.battery_state());

    assert_that!(state).is_equal_to(Ok(BatteryState {
        percent: None,
        usb_power: true,
    }));
    assert_that!(pmic.release().reads).does_not_contain(PERCENT);
}

#[test]
fn battery_state_gauge_passes_up_to_100_and_clamps_above() {
    for (gauge, shown) in [(0, 0), (100, 100), (101, 100), (0xFF, 100)] {
        let mut fake = fake();
        fake.set(STATUS1, BATTERY_ONLY);
        fake.set(PERCENT, gauge);
        let mut pmic = pmic(fake);

        let state = block_on(pmic.battery_state());

        assert_that!(state.map(|s| s.percent)).is_equal_to(Ok(Some(shown)));
    }
}

#[test]
fn battery_state_no_supply_reports_neither() {
    let mut fake = fake();
    fake.set(STATUS1, 0x00);
    let mut pmic = pmic(fake);

    let state = block_on(pmic.battery_state());

    assert_that!(state).is_equal_to(Ok(BatteryState {
        percent: None,
        usb_power: false,
    }));
}

#[test]
fn battery_state_status_failure_returns_bus_error_without_gauge() {
    let mut fake = fake();
    fake.set(STATUS1, BATTERY_ONLY);
    fake.failing_register = Some(STATUS1);
    let mut pmic = pmic(fake);

    let state = block_on(pmic.battery_state());

    assert_that!(state).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
    assert_that!(pmic.release().reads).does_not_contain(PERCENT);
}

#[test]
fn battery_state_gauge_failure_returns_bus_error() {
    let mut fake = fake();
    fake.set(STATUS1, BATTERY_ONLY);
    fake.failing_register = Some(PERCENT);
    let mut pmic = pmic(fake);

    let state = block_on(pmic.battery_state());

    assert_that!(state).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
}

#[test]
fn enable_battery_measurement_sets_adc_and_gauge_keeping_others() {
    let mut fake = fake();
    fake.set(ADC_ENABLE, 0x0C);
    fake.set(GAUGE_ENABLE, 0x02);
    let mut pmic = pmic(fake);

    let result = block_on(pmic.enable_battery_measurement());

    assert_that!(result).is_ok();
    assert_that!(pmic.release().writes).is_equal_to(vec![(ADC_ENABLE, 0x0D), (GAUGE_ENABLE, 0x0A)]);
}

#[test]
fn enable_battery_measurement_gauge_failure_keeps_adc_enabled() {
    let mut fake = fake();
    fake.failing_register = Some(GAUGE_ENABLE);
    let mut pmic = pmic(fake);

    let result = block_on(pmic.enable_battery_measurement());

    assert_that!(result).is_equal_to(Err(Error::Bus(ErrorKind::Bus)));
    assert_that!(pmic.release().writes).is_equal_to(vec![(ADC_ENABLE, 0x01)]);
}

#[test]
fn enable_battery_measurement_already_enabled_writes_nothing() {
    let mut fake = fake();
    fake.set(ADC_ENABLE, 0x01);
    fake.set(GAUGE_ENABLE, 0x08);
    let mut pmic = pmic(fake);

    block_on(pmic.enable_battery_measurement()).unwrap();

    assert_that!(pmic.release().writes).is_empty();
}

#[test]
fn error_display_names_the_pmic_in_lowercase() {
    let error: Error<ErrorKind> = Error::Bus(ErrorKind::Bus);

    assert_that!(error.to_string()).is_equal_to("pmic i2c transfer failed: Bus".to_string());
}

/// Wraps a [`FakeAxp2101`] so every write fails while reads succeed.
#[derive(Debug)]
struct FailingWrites(FakeAxp2101);

impl embedded_hal_async::i2c::ErrorType for FailingWrites {
    type Error = ErrorKind;
}

impl embedded_hal_async::i2c::I2c for FailingWrites {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [embedded_hal_async::i2c::Operation<'_>],
    ) -> Result<(), Self::Error> {
        // A write carrying data after the register byte; the register-only
        // write that starts a read passes.
        let writes_data = operations.iter().any(|operation| {
            matches!(operation, embedded_hal_async::i2c::Operation::Write(bytes) if bytes.len() > 1)
        });
        if writes_data {
            return Err(ErrorKind::Bus);
        }
        self.0.transaction(address, operations).await
    }
}

/// Battery voltage registers whose ADC updates right after the first read
/// of the low byte: 0x0F/0xFF, then 0x10/0x00.
#[derive(Debug)]
struct RollingVoltage(FakeAxp2101);

impl RollingVoltage {
    fn new() -> Self {
        let mut fake = FakeAxp2101::new(ADDRESS);
        fake.set(VBAT_HIGH, 0x0F);
        fake.set(VBAT_LOW, 0xFF);
        Self(fake)
    }
}

impl embedded_hal_async::i2c::ErrorType for RollingVoltage {
    type Error = ErrorKind;
}

impl embedded_hal_async::i2c::I2c for RollingVoltage {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [embedded_hal_async::i2c::Operation<'_>],
    ) -> Result<(), Self::Error> {
        let result = self.0.transaction(address, operations).await;
        if self.0.reads == [VBAT_HIGH, VBAT_LOW] {
            self.0.set(VBAT_HIGH, 0x10);
            self.0.set(VBAT_LOW, 0x00);
        }
        result
    }
}

/// Battery voltage registers whose high byte changes after every read.
#[derive(Debug)]
struct ClimbingVoltage(FakeAxp2101);

impl embedded_hal_async::i2c::ErrorType for ClimbingVoltage {
    type Error = ErrorKind;
}

impl embedded_hal_async::i2c::I2c for ClimbingVoltage {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [embedded_hal_async::i2c::Operation<'_>],
    ) -> Result<(), Self::Error> {
        let result = self.0.transaction(address, operations).await;
        let next = self.0.register(VBAT_HIGH).wrapping_add(1) & 0x3F;
        self.0.set(VBAT_HIGH, next);
        result
    }
}
