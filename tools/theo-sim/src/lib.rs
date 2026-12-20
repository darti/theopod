//! Host simulator for the Theo Pod UI (t-209).
//!
//! The library is pure and unit-tested: [`Backend`] (fake podcast state,
//! driven by a [`Scenario`]), [`FakeWifi`] (fake Wi-Fi radio over the
//! shared `theo-wifi` rules, t-342), [`Alarm`] (fake alarm state, t-232),
//! [`Clock`] (simulation speed), [`Rotation`] (panel orientation), [`Boot`]
//! (BOOT button) and [`snapshot`] (PNG). The Slint glue (`bind`, `keys`,
//! `zoom`, windows and timers) lives in the binary.

pub mod alarm;
pub mod backend;
pub mod backend_wifi;
pub mod boot;
pub mod catalogue;
pub mod clock;
pub mod rotation;
pub mod snapshot;
pub mod ui_strings;

pub use alarm::Alarm;
pub use backend::{Backend, Download, Episode, Network, Playback, Scenario, Show};
pub use backend_wifi::FakeWifi;
pub use boot::{Boot, BootAction, LONG_PRESS_MS};
pub use clock::Clock;
pub use rotation::{Orientation, Rotation};
pub use snapshot::SnapshotError;
