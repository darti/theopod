//! Decoded AXP2101 register values: key timings, causes, power status.

const STATUS1_VBUS_GOOD: u8 = 1 << 5;
const STATUS1_BATTERY_PRESENT: u8 = 1 << 3;

/// A power key press the PMIC latched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerKeyPress {
    /// Released before IRQLEVEL.
    Short,
    /// Held past IRQLEVEL.
    Long,
}

/// Hold time after which the PMIC reports a long press (`0x27` IRQLEVEL).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrqLevel {
    /// 1 s.
    Ms1000 = 0,
    /// 1.5 s, the default.
    Ms1500 = 1,
    /// 2 s.
    Ms2000 = 2,
    /// 2.5 s.
    Ms2500 = 3,
}

impl IrqLevel {
    /// Hold time in milliseconds.
    pub const fn ms(self) -> u32 {
        match self {
            Self::Ms1000 => 1_000,
            Self::Ms1500 => 1_500,
            Self::Ms2000 => 2_000,
            Self::Ms2500 => 2_500,
        }
    }

    pub(super) const fn from_bits(bits: u8) -> Self {
        match bits & 0b11 {
            0 => Self::Ms1000,
            1 => Self::Ms1500,
            2 => Self::Ms2000,
            _ => Self::Ms2500,
        }
    }

    pub(super) const fn bits(self) -> u8 {
        self as u8
    }
}

/// Hold time after which the PMIC cuts the power (`0x27` OFFLEVEL), when
/// [`PowerOffConfig::enabled`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffLevel {
    /// 4 s.
    Ms4000 = 0,
    /// 6 s, the default.
    Ms6000 = 1,
    /// 8 s.
    Ms8000 = 2,
    /// 10 s.
    Ms10000 = 3,
}

impl OffLevel {
    /// Hold time in milliseconds.
    pub const fn ms(self) -> u32 {
        match self {
            Self::Ms4000 => 4_000,
            Self::Ms6000 => 6_000,
            Self::Ms8000 => 8_000,
            Self::Ms10000 => 10_000,
        }
    }

    pub(super) const fn from_bits(bits: u8) -> Self {
        match bits & 0b11 {
            0 => Self::Ms4000,
            1 => Self::Ms6000,
            2 => Self::Ms8000,
            _ => Self::Ms10000,
        }
    }

    pub(super) const fn bits(self) -> u8 {
        self as u8
    }
}

/// Hold time that powers the PMIC on (`0x27` ONLEVEL, eFuse default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnLevel {
    /// 128 ms.
    Ms128 = 0,
    /// 512 ms.
    Ms512 = 1,
    /// 1 s.
    Ms1000 = 2,
    /// 2 s.
    Ms2000 = 3,
}

impl OnLevel {
    /// Hold time in milliseconds.
    pub const fn ms(self) -> u32 {
        match self {
            Self::Ms128 => 128,
            Self::Ms512 => 512,
            Self::Ms1000 => 1_000,
            Self::Ms2000 => 2_000,
        }
    }

    pub(super) const fn from_bits(bits: u8) -> Self {
        match bits & 0b11 {
            0 => Self::Ms128,
            1 => Self::Ms512,
            2 => Self::Ms1000,
            _ => Self::Ms2000,
        }
    }
}

/// Power key timings (`0x27`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyLevels {
    /// Long-press threshold.
    pub irq: IrqLevel,
    /// Hardware power-off threshold.
    pub off: OffLevel,
    /// Power-on threshold.
    pub on: OnLevel,
}

/// Hardware power-off on a long hold (`0x22` PWROFF_EN).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerOffConfig {
    /// A hold past OFFLEVEL acts (bit 1).
    pub enabled: bool,
    /// The hold restarts the PMIC instead of powering it off (bit 0).
    pub restart: bool,
}

/// What last powered the PMIC on (`0x20`, one bit per source).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerOnCause(pub(super) u8);

impl PowerOnCause {
    /// Raw register value.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The power key was held past ONLEVEL (bit 0).
    pub const fn power_key(self) -> bool {
        self.0 & (1 << 0) != 0
    }

    /// The IRQ pin was pulled low (bit 1).
    pub const fn irq_pin(self) -> bool {
        self.0 & (1 << 1) != 0
    }

    /// VBUS was inserted and good (bit 2).
    pub const fn vbus_inserted(self) -> bool {
        self.0 & (1 << 2) != 0
    }

    /// The battery charged above 3.3 V (bit 3).
    pub const fn battery_charged(self) -> bool {
        self.0 & (1 << 3) != 0
    }

    /// A good battery was inserted (bit 4).
    pub const fn battery_inserted(self) -> bool {
        self.0 & (1 << 4) != 0
    }

    /// The power key was held low in EN mode (bit 5).
    pub const fn en_mode(self) -> bool {
        self.0 & (1 << 5) != 0
    }
}

/// What last powered the PMIC off (`0x21`, one bit per source).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerOffCause(pub(super) u8);

impl PowerOffCause {
    /// Raw register value.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The power key was held past OFFLEVEL (bit 0).
    pub const fn power_key_held(self) -> bool {
        self.0 & (1 << 0) != 0
    }

    /// Software asked for it (bit 1).
    pub const fn software(self) -> bool {
        self.0 & (1 << 1) != 0
    }

    /// The power key stayed low in EN mode (bit 2).
    pub const fn en_held_low(self) -> bool {
        self.0 & (1 << 2) != 0
    }

    /// Vsys fell below its threshold, e.g. an empty battery (bit 3).
    pub const fn vsys_undervoltage(self) -> bool {
        self.0 & (1 << 3) != 0
    }

    /// VBUS overvoltage (bit 4).
    pub const fn vbus_overvoltage(self) -> bool {
        self.0 & (1 << 4) != 0
    }

    /// A DC-DC output fell too low (bit 5).
    pub const fn dcdc_undervoltage(self) -> bool {
        self.0 & (1 << 5) != 0
    }

    /// A DC-DC output rose too high (bit 6).
    pub const fn dcdc_overvoltage(self) -> bool {
        self.0 & (1 << 6) != 0
    }

    /// The die overheated (bit 7).
    pub const fn over_temperature(self) -> bool {
        self.0 & (1 << 7) != 0
    }
}

/// Battery current direction (`0x01` bits 6:5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurrentDirection {
    /// No battery current.
    Standby,
    /// The battery charges.
    Charging,
    /// The battery discharges.
    Discharging,
    /// The reserved value 11.
    Reserved,
}

/// Charger state (`0x01` bits 2:0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargerState {
    /// Trickle charge (deeply discharged battery).
    Trickle,
    /// Pre-charge.
    PreCharge,
    /// Constant-current charge.
    ConstantCurrent,
    /// Constant-voltage charge.
    ConstantVoltage,
    /// Charge done.
    Done,
    /// Not charging.
    NotCharging,
    /// A reserved value (6 or 7).
    Reserved(u8),
}

/// USB, battery and charger state (`0x00`, `0x01`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerStatus {
    /// VBUS (USB) is present and good.
    pub vbus_good: bool,
    /// A battery is connected.
    pub battery_present: bool,
    /// Battery current direction.
    pub current: CurrentDirection,
    /// Charger state.
    pub charger: ChargerState,
}

impl PowerStatus {
    pub(super) fn from_registers(status1: u8, status2: u8) -> Self {
        let current = match (status2 >> 5) & 0b11 {
            0 => CurrentDirection::Standby,
            1 => CurrentDirection::Charging,
            2 => CurrentDirection::Discharging,
            _ => CurrentDirection::Reserved,
        };
        let charger = match status2 & 0b111 {
            0 => ChargerState::Trickle,
            1 => ChargerState::PreCharge,
            2 => ChargerState::ConstantCurrent,
            3 => ChargerState::ConstantVoltage,
            4 => ChargerState::Done,
            5 => ChargerState::NotCharging,
            reserved => ChargerState::Reserved(reserved),
        };
        Self {
            vbus_good: status1 & STATUS1_VBUS_GOOD != 0,
            battery_present: status1 & STATUS1_BATTERY_PRESENT != 0,
            current,
            charger,
        }
    }
}

/// Battery level and USB power, as a status bar shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryState {
    /// Gauge percentage, at most 100; `None` without a battery.
    pub percent: Option<u8>,
    /// VBUS (USB) is present and good, so the battery is not draining.
    pub usb_power: bool,
}
