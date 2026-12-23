use super::*;
use crate::{
    catalogue::{MAX_RECORD_BYTES, SubscriptionId},
    media_test_support::{HostMedia, root_for},
    runtime::{FEED_CHUNK, Runtime},
    sync::Depth,
    test_support::Image,
};
use futures::executor::block_on;
use std::{string::String as StdString, vec::Vec as StdVec};

const FIRST: &str = "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000001";
const SECOND: &str = "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000002";
const THIRD: &str = "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000003";
/// Marks a page the fake serves after the feed's own (not fed to the owner).
const NEXT: &str = "?page=2";

/// The storage owner, a one-page feed per URL that names its show, and
/// scripted faults.
struct Io {
    owner: Runtime<HostMedia>,
    fetched: StdVec<StdString>,
    notes: StdVec<SyncNote>,
    scratch: [u8; MAX_RECORD_BYTES],
    /// Unfollows this show when its feed is fetched.
    unfollow_on: Option<(&'static str, SubscriptionId)>,
    /// Fails this feed's fetch.
    fail_on: Option<&'static str>,
    /// Answers the first `SyncEnd` of each feed with a second page.
    second_page: bool,
    /// Answers `SyncEnd` with `Pending` this many times first.
    pending: u32,
    /// The depth of each `SyncStart`, in order.
    depths: StdVec<Depth>,
}

impl SyncIo for Io {
    async fn command(&mut self, command: Command) -> Result<Reply, Error> {
        if let Command::SyncStart(_, _, depth) = &command {
            self.depths.push(*depth);
        }
        if matches!(command, Command::SyncEnd) {
            if self.pending > 0 {
                self.pending -= 1;
                return Ok(Reply::Pending);
            }
            let last = self.fetched.last().map_or("", StdString::as_str);
            if self.second_page && !last.ends_with(NEXT) {
                let next = std::format!("{last}{NEXT}");
                return Ok(Reply::Url(next.as_str().try_into().unwrap()));
            }
        }
        self.owner
            .handle(command, &mut self.scratch)
            .await
            .map_err(|_| Error::Protocol)
    }
    async fn transfer(&mut self, url: &str) -> Result<(), Error> {
        self.fetched.push(url.into());
        if url.ends_with(NEXT) {
            return Ok(());
        }
        if self.fail_on == Some(url) {
            return Err(Error::Protocol);
        }
        if let Some((feed, show)) = self.unfollow_on
            && feed == url
        {
            self.command(Command::Unfollow(show)).await?;
        }
        self.command(Command::SyncHeaders {
            status: 200,
            etag: Default::default(),
            modified: Default::default(),
        })
        .await?;
        let xml = std::format!(
            "<rss><channel><title>{url}</title><item><guid>{url}</guid><title>Episode</title>\
             <enclosure url=\"https://media.radiofrance-podcast.net/a.mp3\" length=\"4\"/>\
             </item></channel></rss>"
        );
        let mut xml = xml.as_bytes();
        while !xml.is_empty() {
            let chunk = heapless::Vec::from_slice(&xml[..xml.len().min(FEED_CHUNK)]).unwrap();
            let Reply::Consumed(used) = self.command(Command::SyncChunk(chunk)).await? else {
                return Err(Error::Protocol);
            };
            xml = &xml[used..];
        }
        Ok(())
    }
    fn note(&mut self, note: SyncNote) {
        self.notes.push(note);
    }
}

fn io_following(image: &Image, feeds: &[&str]) -> Io {
    let mut catalogue = image.create();
    for feed in feeds {
        catalogue.follow(feed).unwrap();
    }
    Io {
        owner: Runtime::new(catalogue, HostMedia::new(root_for(image))),
        fetched: StdVec::new(),
        notes: StdVec::new(),
        scratch: [0; MAX_RECORD_BYTES],
        unfollow_on: None,
        fail_on: None,
        second_page: false,
        pending: 0,
        depths: StdVec::new(),
    }
}

fn io(image: &Image) -> Io {
    io_following(image, &[FIRST, SECOND])
}

/// The title the library lists for `show`.
fn title(io: &mut Io, show: SubscriptionId) -> StdString {
    let Ok(Reply::Subscription(Some(subscription))) =
        block_on(io.command(Command::Subscription(Some(SubscriptionId(show.0 - 1)))))
    else {
        panic!("no subscription {}", show.0);
    };
    subscription.title.as_str().into()
}

// Regression (t-480): following a show synced every followed show, the new
// one last, so it stayed an empty row (no title, no episodes) for minutes.
#[test]
fn synchronize_show_new_show_walks_only_that_feed() {
    let image = Image::new();
    let mut io = io(&image);

    block_on(synchronize_show(&mut io, SubscriptionId(2))).unwrap();

    assert_eq!(io.fetched, [SECOND]);
    assert_eq!(title(&mut io, SubscriptionId(2)), SECOND);
    assert_eq!(title(&mut io, SubscriptionId(1)), "");
}

#[test]
fn synchronize_show_unfollowed_show_walks_nothing() {
    let image = Image::new();
    let mut io = io(&image);

    block_on(synchronize_show(&mut io, SubscriptionId(3))).unwrap();

    assert!(io.fetched.is_empty());
    assert_eq!(title(&mut io, SubscriptionId(1)), "");
    assert_eq!(title(&mut io, SubscriptionId(2)), "");
}

#[test]
fn synchronize_show_after_unfollowed_gap_walks_only_that_feed() {
    let image = Image::new();
    let mut io = io_following(&image, &[FIRST, SECOND, THIRD]);
    block_on(io.command(Command::Unfollow(SubscriptionId(2)))).unwrap();

    block_on(synchronize_show(&mut io, SubscriptionId(2))).unwrap();
    block_on(synchronize_show(&mut io, SubscriptionId(3))).unwrap();

    assert_eq!(io.fetched, [THIRD]);
}

#[test]
fn synchronize_show_first_show_walks_only_that_feed() {
    let image = Image::new();
    let mut io = io(&image);

    block_on(synchronize_show(&mut io, SubscriptionId(1))).unwrap();

    assert_eq!(io.fetched, [FIRST]);
}

#[test]
fn synchronize_show_unknown_zero_walks_nothing() {
    let image = Image::new();
    let mut io = io(&image);

    block_on(synchronize_show(&mut io, SubscriptionId(0))).unwrap();

    assert!(io.fetched.is_empty());
}

#[test]
fn synchronize_show_unfollowed_during_walk_drops_it() {
    let image = Image::new();
    let mut io = io(&image);
    io.unfollow_on = Some((FIRST, SubscriptionId(1)));

    block_on(synchronize(&mut io, Depth::Full)).unwrap();

    assert!(io.notes.contains(&SyncNote::Unfollowed(SubscriptionId(1))));
    assert_eq!(io.fetched, [FIRST, SECOND]);
    assert_eq!(title(&mut io, SubscriptionId(2)), SECOND);
}

#[test]
fn synchronize_failing_feed_stops_with_its_error() {
    let image = Image::new();
    let mut io = io(&image);
    io.fail_on = Some(FIRST);

    let result = block_on(synchronize(&mut io, Depth::Full));

    assert_eq!(result, Err(Error::Protocol));
    assert_eq!(io.fetched, [FIRST]);
    assert!(
        !io.notes
            .iter()
            .any(|note| matches!(note, SyncNote::Unfollowed(_)))
    );
}

#[test]
fn synchronize_show_next_page_fetched_before_checkpoint() {
    let image = Image::new();
    let mut io = io(&image);
    io.second_page = true;

    block_on(synchronize_show(&mut io, SubscriptionId(2))).unwrap();

    assert_eq!(io.fetched, [SECOND.into(), std::format!("{SECOND}{NEXT}")]);
}

#[test]
fn synchronize_show_sweep_within_cap_synced() {
    let image = Image::new();
    let mut io = io(&image);
    // Leaves room for the owner's own sweep steps.
    io.pending = MAX_SWEEP_STEPS / 2;

    block_on(synchronize_show(&mut io, SubscriptionId(2))).unwrap();

    assert_eq!(title(&mut io, SubscriptionId(2)), SECOND);
}

#[test]
fn synchronize_show_sweep_past_cap_fails() {
    let image = Image::new();
    let mut io = io(&image);
    io.pending = MAX_SWEEP_STEPS + 1;

    let result = block_on(synchronize_show(&mut io, SubscriptionId(2)));

    assert_eq!(result, Err(Error::Protocol));
    assert!(io.notes.contains(&SyncNote::SweepCapped));
    assert_eq!(title(&mut io, SubscriptionId(2)), "");
}

#[test]
fn synchronize_every_show_walks_each_in_follow_order() {
    let image = Image::new();
    let mut io = io(&image);

    block_on(synchronize(&mut io, Depth::Full)).unwrap();

    assert_eq!(io.fetched, [FIRST, SECOND]);
    assert_eq!(title(&mut io, SubscriptionId(1)), FIRST);
    assert_eq!(title(&mut io, SubscriptionId(2)), SECOND);
}

#[test]
fn synchronize_first_page_depth_starts_every_show_at_that_depth() {
    // Regression (t-487): between full walks each show asks its first page
    // conditionally.
    let image = Image::new();
    let mut io = io_following(&image, &[FIRST, SECOND]);
    block_on(synchronize(&mut io, Depth::FirstPage)).unwrap();
    assert_eq!(io.depths, [Depth::FirstPage, Depth::FirstPage]);
}

#[test]
fn synchronize_show_first_walk_is_full() {
    let image = Image::new();
    let mut io = io_following(&image, &[FIRST]);
    block_on(synchronize_show(&mut io, SubscriptionId(1))).unwrap();
    assert_eq!(io.depths, [Depth::Full]);
}
