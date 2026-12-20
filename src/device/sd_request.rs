//! Request and reply types of the one-slot mailbox between core 0 and the
//! storage owner (split out of `sd_worker`).

use alloc::vec::Vec;
use embassy_time::Instant;
use theo_podcasts::runtime;
use theo_storage::{littlefs::LogTail, scope::RequestKind};

pub type PodcastRequest = super::Psram<runtime::Command>;
pub(super) enum Command {
    Domain(PodcastRequest),
    /// The boot mount; `wipe` formats the catalogue first (t-445).
    Mount {
        wipe: bool,
    },
    Append(Vec<u8>, LogTarget),
    Tail,
    #[cfg(feature = "sd-check")]
    RotationStart,
    #[cfg(feature = "sd-check")]
    RotationFinish,
}
pub(super) enum LogTarget {
    Live,
    #[cfg(feature = "sd-check")]
    Rotation,
}
impl LogTarget {
    pub(super) fn paths(self) -> (&'static str, &'static str) {
        match self {
            Self::Live => ("/theo.log", "/theo.1.log"),
            #[cfg(feature = "sd-check")]
            Self::Rotation => ("/sdtest2.log", "/sdtest2.1"),
        }
    }
}
impl Command {
    pub(super) fn kind(&self) -> RequestKind {
        match self {
            Self::Mount { .. } => RequestKind::Mount,
            Self::Domain(_) => RequestKind::Podcast,
            Self::Append(..) | Self::Tail => RequestKind::Log,
            #[cfg(feature = "sd-check")]
            Self::RotationStart | Self::RotationFinish => RequestKind::Log,
        }
    }
}
pub(super) struct Request {
    pub(super) command: Command,
    pub(super) deadline: Instant,
}
// Fixed inline replies keep the one-slot mailbox bounded without allocation.
#[allow(clippy::large_enum_variant)]
pub(super) enum Reply {
    Domain(runtime::Reply),
    Done,
    Tail(LogTail),
    /// The log scope is offline until reboot; the bus and podcasts may not be.
    Offline,
}
