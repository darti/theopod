//! Show search on the feed host (t-343): the query URL, a bounded reader of
//! the answer and the view state the search screen binds.
//!
//! The answer is a JSON array of `{"title", "imgUrl", "rssUrl"}` objects.
//! It is read by a small byte-level parser (no allocation, no dependency)
//! that keeps `title` and `rssUrl`, skips every other value and refuses
//! anything malformed.
use crate::{
    catalogue::MAX_URL_BYTES, listing::displayed, radio_france::FeedUrl, sync::SHOW_TITLE_BYTES,
};
use core::fmt::Write as _;
use heapless::{String, Vec};

pub const MAX_QUERY_BYTES: usize = 64;
pub const MAX_RESULTS: usize = 20;
pub const SEARCH_MAX_BODY: usize = 16 * 1024;

const QUERY_PREFIX: &str = "https://rss-rf.aerion.me/search/?query=";
/// Nesting of skipped values; deeper answers are refused.
const MAX_DEPTH: u8 = 8;
/// Unescaped title bytes kept before display shaping cuts it to size.
const RAW_TITLE_BYTES: usize = SHOW_TITLE_BYTES * 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchError {
    /// The query is empty once trimmed.
    Empty,
    /// The trimmed query exceeds [`MAX_QUERY_BYTES`].
    TooLong,
    /// The answer exceeds [`SEARCH_MAX_BODY`].
    Body,
    /// The answer is not the expected JSON.
    Json,
}

/// The search URL of `query`, trimmed and percent-encoded.
pub fn query_url(query: &str) -> Result<String<MAX_URL_BYTES>, SearchError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(SearchError::Empty);
    }
    if query.len() > MAX_QUERY_BYTES {
        return Err(SearchError::TooLong);
    }
    let mut url = String::new();
    // 39 + 64 * 3 bytes at most: the writes cannot fail.
    let _ = url.push_str(QUERY_PREFIX);
    for b in query.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            let _ = url.push(char::from(b));
        } else {
            let _ = write!(url, "%{b:02X}");
        }
    }
    Ok(url)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub title: String<SHOW_TITLE_BYTES>,
    pub feed: String<256>,
    pub followed: bool,
}

/// The show UUID of a search feed URL.
pub fn show_of(feed: &str) -> Option<[u8; 36]> {
    let url = FeedUrl::parse(feed).ok()?;
    url.show.as_bytes().try_into().ok()
}

/// Read a search answer: at most [`MAX_RESULTS`] shows with a displayable
/// title and a bare feed URL (no page), each feed once.
pub fn parse(body: &[u8]) -> Result<Vec<Hit, MAX_RESULTS>, SearchError> {
    if body.len() > SEARCH_MAX_BODY {
        return Err(SearchError::Body);
    }
    let text = core::str::from_utf8(body).map_err(|_| SearchError::Json)?;
    let mut reader = Reader { text, at: 0 };
    let mut hits = Vec::new();
    reader.expect(b'[')?;
    if !reader.eat(b']') {
        loop {
            if let Some(hit) = reader.object()? {
                let known = hits.iter().any(|h: &Hit| h.feed == hit.feed);
                if !known {
                    // Past the cap the rest is still validated, then ignored.
                    let _ = hits.push(hit);
                }
            }
            if reader.eat(b']') {
                break;
            }
            reader.expect(b',')?;
        }
    }
    reader.skip_ws();
    if reader.at != text.len() {
        return Err(SearchError::Json);
    }
    Ok(hits)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        self.skip_ws();
        let found = self.peek() == Some(byte);
        if found {
            self.at += 1;
        }
        found
    }

    fn expect(&mut self, byte: u8) -> Result<(), SearchError> {
        if self.eat(byte) {
            Ok(())
        } else {
            Err(SearchError::Json)
        }
    }

    /// One array element: an object, as a hit when it holds a usable show.
    fn object(&mut self) -> Result<Option<Hit>, SearchError> {
        self.expect(b'{')?;
        let mut title = None;
        let mut rss = None;
        if !self.eat(b'}') {
            loop {
                let key = self.string()?;
                self.expect(b':')?;
                match key.as_str() {
                    "title" => title = self.string_value()?,
                    "rssUrl" => rss = self.string_value()?,
                    _ => self.skip_value(0)?,
                }
                if self.eat(b'}') {
                    break;
                }
                self.expect(b',')?;
            }
        }
        Ok(title.zip(rss).and_then(|(title, rss)| hit(&title, &rss)))
    }

    /// A string value, or `None` (value skipped) for any other type.
    fn string_value(&mut self) -> Result<Option<String<RAW_TITLE_BYTES>>, SearchError> {
        self.skip_ws();
        if self.peek() == Some(b'"') {
            self.string().map(Some)
        } else {
            self.skip_value(0).map(|()| None)
        }
    }

    /// A string at the cursor, unescaped; bytes past the capacity are dropped.
    fn string(&mut self) -> Result<String<RAW_TITLE_BYTES>, SearchError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let rest = &self.text[self.at..];
            let run = rest
                .bytes()
                .position(|b| matches!(b, b'"' | b'\\') || b < 0x20)
                .ok_or(SearchError::Json)?;
            push_clipped(&mut out, &rest[..run]);
            self.at += run;
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let c = self.escape()?;
                    let mut buf = [0; 4];
                    push_clipped(&mut out, c.encode_utf8(&mut buf));
                }
                _ => return Err(SearchError::Json),
            }
        }
    }

    /// The escape after a backslash.
    fn escape(&mut self) -> Result<char, SearchError> {
        let b = self.peek().ok_or(SearchError::Json)?;
        self.at += 1;
        Ok(match b {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let unit = self.hex4()?;
                if (0xD800..0xDC00).contains(&unit) {
                    // A high surrogate needs its low half right behind it.
                    let rest = &self.text.as_bytes()[self.at..];
                    if rest.starts_with(b"\\u") {
                        self.at += 2;
                        let low = self.hex4()?;
                        if (0xDC00..0xE000).contains(&low) {
                            let cp = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                            return Ok(char::from_u32(cp).unwrap_or('\u{fffd}'));
                        }
                        // Not a pair: both units are replaced by one U+FFFD.
                        return Ok('\u{fffd}');
                    }
                }
                char::from_u32(unit).unwrap_or('\u{fffd}')
            }
            _ => return Err(SearchError::Json),
        })
    }

    fn hex4(&mut self) -> Result<u32, SearchError> {
        let digits = self
            .text
            .as_bytes()
            .get(self.at..self.at + 4)
            .ok_or(SearchError::Json)?;
        let mut value = 0;
        for &d in digits {
            value = value * 16 + char::from(d).to_digit(16).ok_or(SearchError::Json)?;
        }
        self.at += 4;
        Ok(value)
    }

    /// Skip one value of any type, validating its shape.
    fn skip_value(&mut self, depth: u8) -> Result<(), SearchError> {
        if depth >= MAX_DEPTH {
            return Err(SearchError::Json);
        }
        self.skip_ws();
        match self.peek().ok_or(SearchError::Json)? {
            b'"' => self.string().map(|_| ()),
            b'{' => {
                self.at += 1;
                if !self.eat(b'}') {
                    loop {
                        self.string()?;
                        self.expect(b':')?;
                        self.skip_value(depth + 1)?;
                        if self.eat(b'}') {
                            break;
                        }
                        self.expect(b',')?;
                    }
                }
                Ok(())
            }
            b'[' => {
                self.at += 1;
                if !self.eat(b']') {
                    loop {
                        self.skip_value(depth + 1)?;
                        if self.eat(b']') {
                            break;
                        }
                        self.expect(b',')?;
                    }
                }
                Ok(())
            }
            _ => self.literal(),
        }
    }

    fn literal(&mut self) -> Result<(), SearchError> {
        let rest = &self.text[self.at..];
        let len = rest
            .bytes()
            .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')))
            .unwrap_or(rest.len());
        let word = &rest[..len];
        let number = word.starts_with(|c: char| c == '-' || c.is_ascii_digit());
        if !(matches!(word, "true" | "false" | "null") || number) {
            return Err(SearchError::Json);
        }
        self.at += len;
        Ok(())
    }
}

/// Append as much of `text` as fits, on a char boundary.
fn push_clipped<const N: usize>(out: &mut String<N>, text: &str) {
    for c in text.chars() {
        if out.push(c).is_err() {
            break;
        }
    }
}

fn hit(title: &str, rss: &str) -> Option<Hit> {
    let title = displayed::<SHOW_TITLE_BYTES>(title);
    // A bare show feed only: `FeedUrl` also takes `?page=N`.
    FeedUrl::parse(rss).ok().filter(|_| !rss.contains('?'))?;
    if title.is_empty() {
        return None;
    }
    Some(Hit {
        title,
        feed: String::try_from(rss).ok()?,
        followed: false,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Searching,
    Done,
    Offline,
    /// The pod has no trusted time, so TLS cannot check the host (ADR-0062).
    NoTime,
    Failed,
}

/// What the network task answers to one sent query.
#[derive(Clone, Debug)]
pub struct Answer {
    pub ticket: u32,
    /// `Err` carries [`Phase::Offline`], [`Phase::NoTime`] or [`Phase::Failed`].
    pub outcome: core::result::Result<Vec<Hit, MAX_RESULTS>, Phase>,
}

/// The view the search screen binds.
pub struct Screen {
    phase: Phase,
    sent: Option<u32>,
    pushes: u16,
    timeout_pushes: u16,
    hits: Vec<Hit, MAX_RESULTS>,
}

impl Screen {
    pub fn new(timeout_pushes: u16) -> Self {
        Self {
            phase: Phase::Idle,
            sent: None,
            pushes: 0,
            timeout_pushes,
            hits: Vec::new(),
        }
    }

    /// A query with `ticket` was handed to the network task.
    pub fn sent(&mut self, ticket: u32) {
        self.phase = Phase::Searching;
        self.sent = Some(ticket);
        self.pushes = 0;
        self.hits.clear();
    }

    /// The radio is off: nothing was sent, and no answer is awaited.
    pub fn offline(&mut self) {
        self.phase = Phase::Offline;
        self.sent = None;
        self.hits.clear();
    }

    /// Apply an answer; one for any ticket but the last sent is dropped.
    pub fn answer(&mut self, answer: &Answer) {
        if self.sent != Some(answer.ticket) {
            return;
        }
        match &answer.outcome {
            Ok(hits) => {
                self.hits = hits.clone();
                self.phase = Phase::Done;
            }
            Err(Phase::Offline) => self.phase = Phase::Offline,
            Err(Phase::NoTime) => self.phase = Phase::NoTime,
            Err(Phase::Failed | Phase::Idle | Phase::Searching | Phase::Done) => {
                self.phase = Phase::Failed;
            }
        }
    }

    /// One UI push: an unanswered query fails after `timeout_pushes`.
    pub fn tick(&mut self) {
        if self.phase != Phase::Searching {
            return;
        }
        self.pushes = self.pushes.saturating_add(1);
        if self.pushes > self.timeout_pushes {
            self.phase = Phase::Failed;
        }
    }

    pub fn followed(&mut self, feed: &str) {
        for hit in self.hits.iter_mut().filter(|h| h.feed == feed) {
            hit.followed = true;
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
