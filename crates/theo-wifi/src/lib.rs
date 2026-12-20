//! Wi-Fi credentials, known networks and scan list rules (t-342).
//!
//! Pure and `no_std`, no allocation. Passwords are never printed and are
//! zeroed on drop.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(test)]
#[macro_use]
extern crate std;

mod credentials;
mod known;
mod language;
mod nearby;
mod pending;
pub mod queue;
pub mod radio;
mod screen;
mod session;
#[cfg(feature = "store")]
mod store;
#[cfg(feature = "store")]
mod store_codec;
#[cfg(all(test, feature = "store"))]
mod test_flash;
pub mod wipe;

pub use credentials::{CredentialError, Passphrase, Ssid};
pub use known::{KnownNetwork, KnownNetworks, MAX_KNOWN, Security, Seen};
pub use language::Language;
pub use nearby::{Away, MAX_NEARBY, Nearby, away, bars, nearby};
pub use pending::Pending;
pub use screen::{Held, Link, MAX_ROWS, Row, Shade, Shown, connect_request, link, row_key};
pub use session::{
    Action, Actions, DEAF_SCANS, Event, Failure, MAX_SEEN, Request, Session, State, View,
};
#[cfg(feature = "store")]
pub use store::{STORE_BUFFER, Store, StoreError};
