//! Bounded Radio France catalogue and persistent episode lifecycle.
//!
//! Audio bodies live in raw 1 MiB allocation units (ADR-0020): the private
//! `units` module persists the bitmap, counter and per-episode extent records
//! in the catalogue, and `unit_media::UnitMedia` is the `media::MediaStore`
//! over them, failing with `unit_media::UnitError`. The catalogue is a redb
//! database (ADR-0022) whose tables are in the private `tables` module.
//! `provision::provision_v3` initializes a v3 card (destructive; explicit
//! provisioning only). `listing` shapes the catalogue for the UI
//! (ADR-0040); `unfollow` forgets an unfollowed show in steps (ADR-0052);
//! `erase` erases every episode's audio in steps (ADR-0053).
#![no_std]
extern crate alloc;
pub mod body;
pub mod catalogue;
pub mod cover;
#[cfg(test)]
extern crate std;

pub mod radio_france;

pub mod download;
pub mod erase;
pub mod first_walks;
pub mod listing;
pub mod media;
#[cfg(test)]
mod media_test_support;
pub mod network_policy;
mod playback;
pub mod provision;
mod provision_guard;
#[cfg(test)]
mod prune_scale_tests;
pub mod reclaim;
pub mod recorded;
pub mod recovery;
pub mod resume;
#[cfg(test)]
mod scale_tests;
pub mod search;
pub mod service;
#[cfg(test)]
mod show_scale_tests;
pub mod sync;
pub mod sync_walk;
mod tables;
#[cfg(test)]
mod test_support;

pub mod subscriptions;

pub mod unfollow;
pub mod unit_media;
pub(crate) mod units;
pub mod walk;

pub mod runtime;

pub mod setup;
pub mod worker;
