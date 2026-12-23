use super::*;
use crate::{catalogue::*, test_support::Image};
use speculoos::prelude::*;
use std::{string::String as StdString, vec::Vec};
const ROOT: &str = "https://rss-rf.aerion.me/rss/4a41823f-f1f7-4725-8380-e428893eb93b";
const ID: SubscriptionId = SubscriptionId(1);
/// Feed a whole buffer, resending what each push did not consume, as the
/// network task does.
trait PushAll {
    fn push_all(
        &mut self,
        cat: &mut Catalogue,
        bytes: &[u8],
        scratch: &mut [u8],
    ) -> Result<(), SyncError>;
}
impl PushAll for SyncSession {
    fn push_all(
        &mut self,
        cat: &mut Catalogue,
        mut bytes: &[u8],
        scratch: &mut [u8],
    ) -> Result<(), SyncError> {
        loop {
            let used = self.push(cat, bytes, scratch)?;
            assert!(used <= bytes.len());
            bytes = &bytes[used..];
            if bytes.is_empty() {
                return Ok(());
            }
            assert!(used > 0, "no progress");
        }
    }
}
fn import(
    cat: &mut Catalogue,
    pages: &[&[u8]],
    prior: Option<Checkpoint>,
    validators: Validators<'_>,
) -> Result<Progress, SyncError> {
    let mut session = SyncSession::new(ID, ROOT, prior).unwrap();
    let mut scratch = [0; MAX_RECORD_BYTES];
    for (page, body) in pages.iter().enumerate() {
        session.response(
            200,
            if page == 0 {
                validators
            } else {
                Validators::default()
            },
        )?;
        for chunk in body.chunks(257) {
            session.push_all(cat, chunk, &mut scratch)?;
        }
        assert_eq!(session.end_page()?, page + 1 < pages.len());
    }
    session.complete(cat, &mut scratch)
}
fn simple(items: &str) -> StdString {
    std::format!("<rss><channel><title>Show</title>{items}</channel></rss>")
}
fn item(guid: &str, title: &str) -> StdString {
    std::format!(
        "<item><title>{title}</title><guid>{guid}</guid><enclosure url='https://cdn.example/{guid}'/></item>"
    )
}
#[test]
fn complete_history_replay_queues_once_and_keeps_read_state() {
    // Regression (t-108): full paginated import queues each identity once across reboot.
    let image = Image::new();
    // Large history uses the immediate-durability file model. Small sync
    // tests retain real sync_all barriers, including failure and reopen.
    let mut cat = image.create();
    let pages = [
        include_bytes!("../fixtures/radio-france-page0.xml").as_slice(),
        include_bytes!("../fixtures/radio-france-page1.xml").as_slice(),
    ];
    let p = import(&mut cat, &pages, None, Validators::default()).unwrap();
    assert_eq!(
        p,
        Progress {
            entries: 134,
            created: 129,
            queued: 129
        }
    );
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.mark_read(EpisodeId(1), &mut scratch).unwrap();
    drop(cat);
    let mut cat = image.reopen();
    let p = import(&mut cat, &pages, None, Validators::default()).unwrap();
    assert_eq!(
        p,
        Progress {
            entries: 134,
            created: 0,
            queued: 0
        }
    );
    assert!(
        cat.get(EpisodeId(1), &mut scratch)
            .unwrap()
            .unwrap()
            .state
            .read
    );
    let body = simple(
        &(item("e0c4bd07-bf68-4880-8c69-b28cefbc87bf", "changed") + &item("new-guid", "new")),
    );
    let p = import(
        &mut cat,
        &[body.as_bytes()],
        None,
        Validators {
            etag: Some("new"),
            last_modified: None,
        },
    )
    .unwrap();
    assert_eq!(
        p,
        Progress {
            entries: 2,
            created: 1,
            queued: 1
        }
    );
    let mut ids = Vec::new();
    let mut after = None;
    loop {
        let page = cat.scan(after, &mut scratch, |e| ids.push(e.id)).unwrap();
        if !page.has_more {
            break;
        }
        after = page.resume_after;
    }
    assert_eq!(ids.len(), 130);
    let e = cat.get(EpisodeId(1), &mut scratch).unwrap().unwrap();
    assert!(e.state.read);
    assert_eq!(e.metadata.title, "changed");
}
#[test]
fn validators_commit_only_after_all_pages_and_304_is_a_noop() {
    // Regression (t-108): root validators alone cannot certify unvisited history pages.
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let body = simple(&item("a", "old"));
    import(
        &mut cat,
        &[body.as_bytes()],
        None,
        Validators {
            etag: Some("old"),
            last_modified: Some("date"),
        },
    )
    .unwrap();
    drop(cat);
    let mut cat = image.reopen();
    let old = cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap();
    assert_eq!(old.etag, "old");
    assert_eq!(old.pages, 1);
    let writes = image.disk.state().writes;
    let mut unchanged = SyncSession::new(ID, ROOT, Some(old.clone())).unwrap();
    assert_eq!(unchanged.conditional().etag, Some("old"));
    unchanged.response(304, Validators::default()).unwrap();
    assert!(!unchanged.end_page().unwrap());
    assert_eq!(
        unchanged.complete(&mut cat, &mut scratch).unwrap(),
        Progress::default()
    );
    assert_eq!(image.disk.state().writes, writes);
    let mut interrupted = SyncSession::new(ID, ROOT, Some(old.clone())).unwrap();
    interrupted
        .response(
            200,
            Validators {
                etag: Some("new"),
                last_modified: None,
            },
        )
        .unwrap();
    interrupted
        .push_all(&mut cat, b"<rss><channel>", &mut scratch)
        .unwrap();
    assert!(interrupted.end_page().is_err());
    assert!(interrupted.complete(&mut cat, &mut scratch).is_err());
    assert_eq!(
        cat.sync_checkpoint(ID, &mut scratch).unwrap(),
        Some(old.clone())
    );
    let page = std::format!(
        "<rss xmlns:atom='http://www.w3.org/2005/Atom'><channel><atom:link rel='next' href='{ROOT}?page=1'/>{}</channel></rss>",
        item("b", "new")
    );
    let mut interrupted = SyncSession::new(ID, ROOT, Some(old.clone())).unwrap();
    interrupted
        .response(
            200,
            Validators {
                etag: Some("new"),
                last_modified: None,
            },
        )
        .unwrap();
    interrupted
        .push_all(&mut cat, page.as_bytes(), &mut scratch)
        .unwrap();
    assert!(interrupted.end_page().unwrap());
    assert!(interrupted.complete(&mut cat, &mut scratch).is_err());
    assert_eq!(cat.sync_checkpoint(ID, &mut scratch).unwrap(), Some(old));
    import(
        &mut cat,
        &[page.as_bytes(), simple("").as_bytes()],
        None,
        Validators {
            etag: Some("multi"),
            last_modified: None,
        },
    )
    .unwrap();
    let checkpoint = cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap();
    let mut session = SyncSession::new(ID, ROOT, Some(checkpoint)).unwrap();
    assert!(session.conditional().etag.is_none());
    assert!(session.response(304, Validators::default()).is_err());
}
#[test]
fn failed_final_commit_is_replayable_after_reopen() {
    // Regression (t-108): a failed completion cannot expose new validators or duplicate jobs.
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let old_body = simple(&item("a", "old"));
    import(
        &mut cat,
        &[old_body.as_bytes()],
        None,
        Validators {
            etag: Some("old"),
            last_modified: None,
        },
    )
    .unwrap();
    let old = cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap();
    let new_body = simple(&(item("a", "changed") + &item("b", "new")));
    let mut session = SyncSession::new(ID, ROOT, Some(old.clone())).unwrap();
    session
        .response(
            200,
            Validators {
                etag: Some("new"),
                last_modified: None,
            },
        )
        .unwrap();
    session
        .push_all(&mut cat, new_body.as_bytes(), &mut scratch)
        .unwrap();
    assert!(!session.end_page().unwrap());
    image.disk.state().fail_writes = true;
    assert!(session.complete(&mut cat, &mut scratch).is_err());
    assert!(matches!(
        cat.sync_checkpoint(ID, &mut scratch),
        Err(Error::Disabled)
    ));
    drop(cat);
    image.disk.state().fail_writes = false;
    let mut cat = image.reopen();
    assert_eq!(cat.sync_checkpoint(ID, &mut scratch).unwrap(), Some(old));
    let p = import(
        &mut cat,
        &[new_body.as_bytes()],
        None,
        Validators::default(),
    )
    .unwrap();
    assert_eq!(p.created, 0);
    assert_eq!(p.queued, 0);
    assert!(
        cat.sync_checkpoint(ID, &mut scratch)
            .unwrap()
            .unwrap()
            .etag
            .is_empty()
    );
}
// Regression (t-133): each episode commits on its own, so a failure or crash
// mid-page keeps the earlier ones; resyncing the page creates no duplicates.
#[test]
fn failure_mid_page_resyncs_without_duplicates() {
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let body = simple(&(item("a", "A") + &item("b", "B") + &item("c", "C")));
    let mut session = SyncSession::new(ID, ROOT, None).unwrap();
    session.response(200, Validators::default()).unwrap();
    let first = simple(&(item("a", "A") + &item("b", "B")));
    // Items "a" and "b" arrive and commit; the power is lost before "c".
    let cut = first.find("</channel>").unwrap();
    session
        .push_all(&mut cat, &first.as_bytes()[..cut], &mut scratch)
        .unwrap();
    image.crash();
    drop((session, cat));
    let mut cat = image.reopen();
    assert!(cat.sync_checkpoint(ID, &mut scratch).unwrap().is_none());
    let mut seen = 0;
    cat.scan(None, &mut scratch, |_| seen += 1).unwrap();
    assert_eq!(seen, 2);
    let progress = import(&mut cat, &[body.as_bytes()], None, Validators::default()).unwrap();
    assert_eq!(progress.entries, 3);
    assert_eq!(progress.created, 1);
    let mut ids = Vec::new();
    cat.scan(None, &mut scratch, |e| ids.push(e.id.0)).unwrap();
    assert_eq!(ids, [1, 2, 3]);
}
#[test]
fn malformed_response_poisoning_cannot_be_bypassed() {
    // Regression (t-108): callers cannot turn malformed/oversized/unsolicited responses into success.
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    for status in [206, 301, 404, 500, 304] {
        let mut session = SyncSession::new(ID, ROOT, None).unwrap();
        assert!(session.response(status, Validators::default()).is_err());
        assert!(session.complete(&mut cat, &mut scratch).is_err());
    }
    let mut session = SyncSession::new(ID, ROOT, None).unwrap();
    session.response(200, Validators::default()).unwrap();
    let bad = simple(&item("a", "a")).replace("</rss>", "</bad>");
    assert!(
        session
            .push_all(&mut cat, bad.as_bytes(), &mut scratch)
            .is_err()
    );
    assert!(session.end_page().is_err());
    assert!(session.complete(&mut cat, &mut scratch).is_err());
    assert!(cat.sync_checkpoint(ID, &mut scratch).unwrap().is_none());
}
#[test]
fn header_and_chunk_limits_fail_without_completing() {
    // Regression (t-108): oversized transport input and unsafe validators cannot be saved.
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    for etag in ["x\r\ny".into(), "x".repeat(513)] {
        let mut session = SyncSession::new(ID, ROOT, None).unwrap();
        assert!(
            session
                .response(
                    200,
                    Validators {
                        etag: Some(&etag),
                        last_modified: None
                    }
                )
                .is_err()
        );
        assert!(session.complete(&mut cat, &mut scratch).is_err());
    }
    let mut session = SyncSession::new(ID, ROOT, None).unwrap();
    session.response(200, Validators::default()).unwrap();
    assert!(
        session
            .push_all(&mut cat, &[b' '; MAX_CHUNK_BYTES + 1], &mut scratch)
            .is_err()
    );
    assert!(session.complete(&mut cat, &mut scratch).is_err());
}

// Regression (t-133): one push makes at most one commit. It stops after the
// first episode whose upsert committed, or after `MAX_CHUNK_ITEMS` known
// episodes, and the caller resends the rest; the parser resumes mid-chunk.
#[test]
fn push_stops_after_one_commit_and_resumes_from_the_rest() {
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let items: StdString = (0..6).map(|i| item(&std::format!("g{i}"), "T")).collect();
    let body = simple(&items);
    let mut session = SyncSession::new(ID, ROOT, None).unwrap();
    session.response(200, Validators::default()).unwrap();
    let mut rest = body.as_bytes();
    let mut pushes = 0;
    while !rest.is_empty() {
        let commits = cat.commits();
        let used = session.push(&mut cat, rest, &mut scratch).unwrap();
        assert!(cat.commits() - commits <= 1);
        assert!(used > 0);
        rest = &rest[used..];
        pushes += 1;
    }
    // Six new episodes: six commits, then the closing tags.
    assert_eq!(pushes, 7);
    assert!(!session.end_page().unwrap());
    assert_eq!(session.complete(&mut cat, &mut scratch).unwrap().created, 6);
    // Replayed unchanged: no commit, `MAX_CHUNK_ITEMS` episodes per push.
    let mut session = SyncSession::new(ID, ROOT, None).unwrap();
    session.response(200, Validators::default()).unwrap();
    let commits = cat.commits();
    let first = session
        .push(&mut cat, body.as_bytes(), &mut scratch)
        .unwrap();
    assert_eq!(cat.commits(), commits);
    let fourth = body
        .match_indices("</item>")
        .nth(MAX_CHUNK_ITEMS - 1)
        .unwrap()
        .0;
    assert_eq!(first, fourth + "</item>".len());
    session
        .push_all(&mut cat, &body.as_bytes()[first..], &mut scratch)
        .unwrap();
    assert!(!session.end_page().unwrap());
    let progress = session.complete(&mut cat, &mut scratch).unwrap();
    assert_eq!((progress.entries, progress.created), (6, 0));
}
#[test]
fn restarted_session_syncs_like_a_new_one() {
    // Regression (t-133): the runtime restarts one session in place (a new
    // one is a 20 KB stack temporary on core1); no sync state may survive.
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let page = simple(&(item("a", "A") + &item("b", "B")));
    let mut session = SyncSession::new(ID, ROOT, None).unwrap();
    session
        .response(
            200,
            Validators {
                etag: Some("first"),
                last_modified: Some("date"),
            },
        )
        .unwrap();
    session
        .push_all(&mut cat, page.as_bytes(), &mut scratch)
        .unwrap();
    assert!(!session.end_page().unwrap());
    let first = session.complete(&mut cat, &mut scratch).unwrap();
    assert_eq!((first.entries, first.created), (2, 2));
    // A completed session is spent: its checkpoint is saved once.
    assert!(matches!(
        session.complete(&mut cat, &mut scratch),
        Err(SyncError::Incomplete)
    ));
    let prior = cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap();
    // A refused restart leaves the session as it was.
    assert!(matches!(
        session.restart(SubscriptionId(0), ROOT, Some(prior.clone()), Depth::Full),
        Err(FeedError::Source)
    ));
    assert!(matches!(
        session.complete(&mut cat, &mut scratch),
        Err(SyncError::Incomplete)
    ));
    session
        .restart(ID, ROOT, Some(prior.clone()), Depth::Full)
        .unwrap();
    let fresh = SyncSession::new(ID, ROOT, Some(prior.clone())).unwrap();
    assert_eq!(session.conditional().etag, fresh.conditional().etag);
    assert_eq!(session.conditional().etag, Some("first"));
    assert_eq!(
        session.conditional().last_modified,
        fresh.conditional().last_modified
    );
    session
        .response(
            200,
            Validators {
                etag: Some("second"),
                last_modified: None,
            },
        )
        .unwrap();
    session
        .push_all(&mut cat, page.as_bytes(), &mut scratch)
        .unwrap();
    assert!(!session.end_page().unwrap());
    let second = session.complete(&mut cat, &mut scratch).unwrap();
    assert_eq!((second.entries, second.created), (2, 0));
    let saved = cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap();
    assert_eq!(saved.etag, "second");
    assert_eq!(saved.last_modified, "");
    assert_eq!(saved.pages, 1);
    assert_eq!(saved.generation, prior.generation + 1);
}

#[test]
fn init_idle_matches_idle_on_poisoned_memory() {
    // Regression (t-205): the in-place idle session is the same value as `idle()`.
    let mut memory = std::boxed::Box::new(core::mem::MaybeUninit::<SyncSession>::uninit());
    // SAFETY: the allocation is valid for one session; bytes are poison, not a value.
    unsafe {
        memory
            .as_mut_ptr()
            .cast::<u8>()
            .write_bytes(0xAA, size_of::<SyncSession>())
    };
    let built = SyncSession::init_idle(&mut memory);
    let idle = SyncSession::idle();
    assert_eq!(built.id, idle.id);
    assert_eq!(built.url, idle.url);
    assert_eq!(built.checkpoint, idle.checkpoint);
    assert_eq!(built.prior, idle.prior);
    assert!(built.phase == Phase::Failed);
    assert_eq!((built.page, built.unchanged), (0, false));
    assert_eq!(built.progress, idle.progress);
    assert_eq!(built.seen.inserted(), 0);
    assert!(built.cursor.is_none());
    assert!(!built.parser.finish().is_ok());
    // It restarts like any idle session.
    built.restart(ID, ROOT, None, Depth::Full).unwrap();
}

#[test]
fn checkpoint_keeps_the_first_page_title() {
    // Regression (t-267): the Library shows the channel title, kept with the
    // checkpoint of the last complete sync.
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let first = std::format!(
        "<rss xmlns:atom='http://www.w3.org/2005/Atom'><channel><title>Les Odyssées</title>\
         <atom:link rel='next' href='{ROOT}?page=1'/>{}</channel></rss>",
        item("a", "one")
    );
    let last = "<rss><channel><title>Page deux</title></channel></rss>";
    import(
        &mut cat,
        &[first.as_bytes(), last.as_bytes()],
        None,
        Validators::default(),
    )
    .unwrap();
    let checkpoint = cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap();
    assert_eq!(checkpoint.title, "Les Odyssées");
}
#[test]
fn untitled_checkpoint_asks_unconditionally_once() {
    // Regression (t-267): a card synced before titles existed must fetch the
    // feed again rather than get a 304 that never brings the title.
    let mut checkpoint = Checkpoint {
        feed: ROOT.try_into().unwrap(),
        etag: "e".try_into().unwrap(),
        last_modified: String::new(),
        pages: 1,
        generation: 1,
        title: String::new(),
        current: false,
        cover: String::new(),
    };
    let session = SyncSession::new(ID, ROOT, Some(checkpoint.clone())).unwrap();
    assert!(session.conditional().etag.is_none());
    checkpoint.current = true;
    let session = SyncSession::new(ID, ROOT, Some(checkpoint)).unwrap();
    assert_eq!(session.conditional().etag, Some("e"));
}
#[test]
fn untitled_feed_checkpoint_still_asks_conditionally() {
    // Regression (t-266): a feed without a channel title, once saved as v2,
    // must still get its 304 instead of a full refetch every sync.
    let checkpoint = Checkpoint {
        feed: ROOT.try_into().unwrap(),
        etag: "e".try_into().unwrap(),
        last_modified: String::new(),
        pages: 1,
        generation: 1,
        title: String::new(),
        current: true,
        cover: String::new(),
    };
    let mut buf = [0; MAX_RECORD_BYTES];
    let n = checkpoint.encode(&mut buf).unwrap();
    let decoded = Checkpoint::decode(&buf[..n]).unwrap();
    assert!(decoded.current);
    let session = SyncSession::new(ID, ROOT, Some(decoded)).unwrap();
    assert_eq!(session.conditional().etag, Some("e"));
}
#[test]
fn checkpoint_decode_rejects_malformed_records() {
    let checkpoint = Checkpoint {
        feed: ROOT.try_into().unwrap(),
        etag: "e".try_into().unwrap(),
        last_modified: "m".try_into().unwrap(),
        pages: 1,
        generation: 1,
        title: "Show".try_into().unwrap(),
        current: true,
        cover: String::new(),
    };
    let mut buf = [0; MAX_RECORD_BYTES];
    let n = checkpoint.encode(&mut buf).unwrap();
    // Unknown version.
    let mut bad = buf[..n].to_vec();
    bad[0] = 4;
    assert_eq!(Checkpoint::decode(&bad), None);
    // A title length running past the record.
    let mut bad = buf[..n].to_vec();
    bad[19..21].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(Checkpoint::decode(&bad), None);
    // Trailing bytes.
    let mut bad = buf[..n].to_vec();
    bad.push(0);
    assert_eq!(Checkpoint::decode(&bad), None);
}
fn legacy_record(version: u8, fields: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(version);
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&3u64.to_le_bytes());
    for field in fields {
        out.extend_from_slice(&(field.len() as u16).to_le_bytes());
    }
    for field in fields {
        out.extend_from_slice(field.as_bytes());
    }
    out
}
fn sample_checkpoint() -> Checkpoint {
    Checkpoint {
        feed: ROOT.try_into().unwrap(),
        etag: "e".try_into().unwrap(),
        last_modified: "m".try_into().unwrap(),
        pages: 2,
        generation: 3,
        title: "Émission".try_into().unwrap(),
        current: true,
        cover: COVER.try_into().unwrap(),
    }
}
const COVER: &str = "https://api.radiofrance.fr/v1/services/embed/image/x?preset=568x568";
#[test]
fn checkpoint_v3_round_trips_cover() {
    let checkpoint = sample_checkpoint();
    let mut buf = [0; MAX_RECORD_BYTES];
    let n = checkpoint.encode(&mut buf).unwrap();
    assert_that!(buf[0]).is_equal_to(3);
    assert_that!(Checkpoint::decode(&buf[..n])).is_equal_to(Some(checkpoint));
    assert_that!(Checkpoint::decode(&buf[..n - 1])).is_none();
}
#[test]
fn checkpoint_v2_decodes_not_current_with_title() {
    let v2 = legacy_record(2, &[ROOT, "e", "m", "Émission"]);
    let decoded = Checkpoint::decode(&v2).unwrap();
    assert_that!(decoded.title.as_str()).is_equal_to("Émission");
    assert_that!(decoded.cover.as_str()).is_equal_to("");
    assert_that!(decoded.current).is_false();
    let mut trailing = v2;
    trailing.push(0);
    assert_that!(Checkpoint::decode(&trailing)).is_none();
}
#[test]
fn checkpoint_v1_decodes_not_current() {
    let v1 = legacy_record(1, &[ROOT, "e", "m"]);
    let mut expected = sample_checkpoint();
    expected.title = String::new();
    expected.cover = String::new();
    expected.current = false;
    assert_that!(Checkpoint::decode(&v1)).is_equal_to(Some(expected));
    let mut trailing = v1;
    trailing.push(0);
    assert_that!(Checkpoint::decode(&trailing)).is_none();
}
#[test]
fn conditional_after_v2_prior_is_unconditional() {
    // Regression (t-265): a v2 checkpoint has no cover, so its next sync
    // must fetch the feed again once instead of getting a 304.
    let mut prior = Checkpoint::decode(&legacy_record(2, &[ROOT, "e", "m", "Émission"])).unwrap();
    prior.pages = 1;
    let session = SyncSession::new(ID, ROOT, Some(prior)).unwrap();
    assert_that!(session.conditional().etag).is_none();
    assert_that!(session.conditional().last_modified).is_none();
}
#[test]
fn end_page_stores_cover_of_first_page() {
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let first = std::format!(
        "<rss xmlns:atom='http://www.w3.org/2005/Atom' xmlns:itunes='http://www.itunes.com/dtds/podcast-1.0.dtd'>\
         <channel><title>Show</title><itunes:image href='{COVER}'/>\
         <atom:link rel='next' href='{ROOT}?page=1'/>{}</channel></rss>",
        item("a", "one")
    );
    let last = "<rss><channel><title>Page deux</title></channel></rss>";
    import(
        &mut cat,
        &[first.as_bytes(), last.as_bytes()],
        None,
        Validators::default(),
    )
    .unwrap();
    let checkpoint = cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap();
    assert_that!(checkpoint.cover.as_str()).is_equal_to(COVER);
    assert_that!(checkpoint.current).is_true();
}
#[test]
fn show_title_cuts_on_a_char_boundary() {
    let long = "é".repeat(SHOW_TITLE_BYTES);
    let cut = show_title(&long);
    assert_eq!(cut.len(), SHOW_TITLE_BYTES);
    assert!(cut.chars().all(|c| c == 'é'));
    let odd = std::format!("a{long}");
    assert_eq!(show_title(&odd).len(), SHOW_TITLE_BYTES - 1);
}

/// A paginated history fully walked once, its first page carrying `etag`.
fn paginated(cat: &mut Catalogue, etag: &str) -> Checkpoint {
    let page = std::format!(
        "<rss xmlns:atom='http://www.w3.org/2005/Atom'><channel><atom:link rel='next' href='{ROOT}?page=1'/>{}</channel></rss>",
        item("b", "new")
    );
    import(
        cat,
        &[page.as_bytes(), simple("").as_bytes()],
        None,
        Validators {
            etag: Some(etag),
            last_modified: None,
        },
    )
    .unwrap();
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap()
}

#[test]
fn first_page_depth_paginated_history_unchanged_is_a_noop() {
    // Regression (t-487): a 304 on the first page spares the history walk
    // between full walks; it writes nothing.
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let prior = paginated(&mut cat, "multi");
    let writes = image.disk.state().writes;
    let mut session = SyncSession::idle();
    session
        .restart(ID, ROOT, Some(prior), Depth::FirstPage)
        .unwrap();
    assert_that!(session.conditional().etag).is_equal_to(Some("multi"));
    session.response(304, Validators::default()).unwrap();
    assert_that!(session.end_page().unwrap()).is_false();
    assert_that!(session.complete(&mut cat, &mut scratch).unwrap())
        .is_equal_to(Progress::default());
    assert_that!(image.disk.state().writes).is_equal_to(writes);
}

#[test]
fn full_depth_paginated_history_is_unconditional() {
    let image = Image::new();
    let mut cat = image.create();
    let prior = paginated(&mut cat, "multi");
    let mut session = SyncSession::idle();
    session.restart(ID, ROOT, Some(prior), Depth::Full).unwrap();
    assert_that!(session.conditional().etag).is_none();
}

#[test]
fn first_page_depth_changed_first_page_walks_every_page() {
    // A 200 at `FirstPage` walks the whole history as at `Full` (ADR-0071).
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let prior = paginated(&mut cat, "multi");
    let mut session = SyncSession::idle();
    session
        .restart(ID, ROOT, Some(prior), Depth::FirstPage)
        .unwrap();
    let first = std::format!(
        "<rss xmlns:atom='http://www.w3.org/2005/Atom'><channel><atom:link rel='next' href='{ROOT}?page=1'/>{}{}</channel></rss>",
        item("c", "newer"),
        item("b", "new")
    );
    let older = simple(&item("a", "old"));
    for (page, body) in [first.as_bytes(), older.as_bytes()].iter().enumerate() {
        let validators = Validators {
            etag: (page == 0).then_some("changed"),
            last_modified: None,
        };
        session.response(200, validators).unwrap();
        for chunk in body.chunks(257) {
            session.push_all(&mut cat, chunk, &mut scratch).unwrap();
        }
        assert_that!(session.end_page().unwrap()).is_equal_to(page == 0);
    }
    let progress = session.complete(&mut cat, &mut scratch).unwrap();
    assert_that!(progress.created).is_equal_to(2);
    let saved = cat.sync_checkpoint(ID, &mut scratch).unwrap().unwrap();
    assert_that!(saved.etag.as_str()).is_equal_to("changed");
    assert_that!(saved.pages).is_equal_to(2);
}

#[test]
fn first_page_depth_not_current_history_is_unconditional() {
    // A checkpoint saved before covers is never trusted, at any depth.
    let image = Image::new();
    let mut cat = image.create();
    let mut prior = paginated(&mut cat, "multi");
    prior.current = false;
    let mut session = SyncSession::idle();
    session
        .restart(ID, ROOT, Some(prior), Depth::FirstPage)
        .unwrap();
    assert_that!(session.conditional().etag).is_none();
}
