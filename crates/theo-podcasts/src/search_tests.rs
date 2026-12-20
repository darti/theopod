use super::*;
use speculoos::prelude::*;

const FIXTURE: &str = r#"[{"title":"Les Odyssées","imgUrl":"https://api.radiofrance.fr/sapik/images/2bab1da1-f313-4183-88f3-d31acfdb9079/568x568","rssUrl":"https://rss-rf.aerion.me/rss/c361798b-d6e3-4282-ba0a-ebb051b9e424"},{"title":"Les Odyssées à l'école des sorciers","imgUrl":"https://api.radiofrance.fr/sapik/images/0d5b08a3-daee-41b3-b1bc-13eb4f9a50d1/568x568","rssUrl":"https://rss-rf.aerion.me/rss/735ba01e-b25e-4c4b-9d41-690ca3adaca8"},{"title":"Les Odyssées du château de Versailles","imgUrl":"https://api.radiofrance.fr/sapik/images/2739c935-50c8-44bd-bf8d-54495f316abc/568x568","rssUrl":"https://rss-rf.aerion.me/rss/ee378b44-024d-48cd-a626-0f374f23f750"}]"#;

fn feed(n: u32) -> std::string::String {
    std::format!("https://rss-rf.aerion.me/rss/c361798b-d6e3-4282-ba0a-{n:012x}")
}

fn body_of(objects: &[std::string::String]) -> std::string::String {
    std::format!("[{}]", objects.join(","))
}

fn object(title: &str, rss: &str) -> std::string::String {
    std::format!(r#"{{"title":"{title}","rssUrl":"{rss}"}}"#)
}

#[test]
fn query_url_encodes_accents_and_spaces() {
    assert_that!(query_url("  été avec ").unwrap().as_str())
        .is_equal_to("https://rss-rf.aerion.me/search/?query=%C3%A9t%C3%A9%20avec");
}

#[test]
fn query_url_rejects_empty_and_long() {
    assert_that!(query_url("")).is_equal_to(Err(SearchError::Empty));
    assert_that!(query_url("   ")).is_equal_to(Err(SearchError::Empty));
    assert_that!(query_url(&"a".repeat(65))).is_equal_to(Err(SearchError::TooLong));
    assert_that!(query_url(&"a".repeat(64))).is_ok();
}

#[test]
fn query_url_escapes_reserved_characters() {
    assert_that!(query_url("a&b=c#d/é?+").unwrap().as_str())
        .is_equal_to("https://rss-rf.aerion.me/search/?query=a%26b%3Dc%23d%2F%C3%A9%3F%2B");
}

#[test]
fn parse_reads_title_and_feed() {
    let hits = parse(FIXTURE.as_bytes()).unwrap();
    assert_that!(hits.len()).is_equal_to(3);
    assert_that!(hits[0].title.as_str()).is_equal_to("Les Odyssées");
    assert_that!(hits[0].feed.as_str())
        .is_equal_to("https://rss-rf.aerion.me/rss/c361798b-d6e3-4282-ba0a-ebb051b9e424");
    assert_that!(hits[0].followed).is_false();
    assert_that!(hits[1].title.as_str()).is_equal_to("Les Odyssées à l'école des sorciers");
}

#[test]
fn parse_empty_array() {
    assert_that!(parse(b"[]").unwrap().len()).is_equal_to(0);
    assert_that!(parse(b" [ ] \n").unwrap().len()).is_equal_to(0);
}

#[test]
fn parse_decodes_escapes_and_surrogates() {
    let body = body_of(&[object(
        r#"A \"b\" \\ \/ \u2019 \ud83c\udfb5 \u00e9"#,
        &feed(1),
    )]);
    let hits = parse(body.as_bytes()).unwrap();
    assert_that!(hits[0].title.as_str()).is_equal_to("A \"b\" \\ / ’ 🎵 é");
    let lone = body_of(&[object(r"x\ud83cy", &feed(1))]);
    assert_that!(parse(lone.as_bytes()).unwrap()[0].title.as_str()).is_equal_to("x\u{fffd}y");
}

#[test]
fn parse_sanitises_titles() {
    let body = body_of(&[object(r"  \u202eAbc\ndef  ", &feed(1))]);
    let hits = parse(body.as_bytes()).unwrap();
    assert_that!(hits[0].title.as_str()).is_equal_to("Abc def");
}

#[test]
fn parse_drops_bad_feeds_and_duplicates() {
    let body = body_of(&[
        object(
            "Other host",
            "https://evil.example/rss/c361798b-d6e3-4282-ba0a-000000000001",
        ),
        object("Paged", &std::format!("{}?page=1", feed(2))),
        object("Good", &feed(3)),
        object("Again", &feed(3)),
        object("   ", &feed(4)),
        object("Last", &feed(5)),
    ]);
    let hits = parse(body.as_bytes()).unwrap();
    let titles: std::vec::Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
    assert_that!(titles).is_equal_to(std::vec!["Good", "Last"]);
}

#[test]
fn parse_skips_unknown_keys_and_types() {
    let body = std::format!(
        r#"[{{"id":12.5e3,"x":null,"ok":true,"no":false,"n":{{"a":[1,{{"b":"c\"]"}},[]]}},"title":"T","list":[null,"s"],"rssUrl":"{}","neg":-1}}, {{"title":5,"rssUrl":null}}]"#,
        feed(1)
    );
    let hits = parse(body.as_bytes()).unwrap();
    assert_that!(hits.len()).is_equal_to(1);
    assert_that!(hits[0].title.as_str()).is_equal_to("T");
}

#[test]
fn parse_caps_results() {
    let objects: std::vec::Vec<_> = (0..25).map(|n| object("T", &feed(n))).collect();
    let body = body_of(&objects);
    assert_that!(parse(body.as_bytes()).unwrap().len()).is_equal_to(MAX_RESULTS);
}

#[test]
fn parse_rejects_malformed() {
    let good = body_of(&[object("T", &feed(1))]);
    assert_that!(parse(&good.as_bytes()[..good.len() - 2])).is_equal_to(Err(SearchError::Json));
    assert_that!(parse(br#"{"title":"T"}"#)).is_equal_to(Err(SearchError::Json));
    assert_that!(parse(b"[] x")).is_equal_to(Err(SearchError::Json));
    assert_that!(parse(b"")).is_equal_to(Err(SearchError::Json));
    assert_that!(parse(b"[{\"title\":\"a\nb\"}]")).is_equal_to(Err(SearchError::Json));
    assert_that!(parse(b"[{\"title\":\"\xff\"}]")).is_equal_to(Err(SearchError::Json));
    assert_that!(parse(b"[{\"title\":\"\\q\"}]")).is_equal_to(Err(SearchError::Json));
    assert_that!(parse(b"[{\"a\":[[[[[[[[[[[[[[[[[[[[]]]]]]]]]]]]]]]]]]]}]"))
        .is_equal_to(Err(SearchError::Json));
    let big = std::format!("[{}]", " ".repeat(SEARCH_MAX_BODY));
    assert_that!(parse(big.as_bytes())).is_equal_to(Err(SearchError::Body));
}

fn answer(ticket: u32) -> Answer {
    let mut hits = heapless::Vec::new();
    let _ = hits.push(Hit {
        title: heapless::String::try_from("T").unwrap(),
        feed: heapless::String::try_from(feed(1).as_str()).unwrap(),
        followed: false,
    });
    Answer {
        ticket,
        outcome: Ok(hits),
    }
}

#[test]
fn screen_ignores_stale_answer() {
    let mut screen = Screen::new(3);
    assert_that!(screen.phase()).is_equal_to(Phase::Idle);
    screen.sent(1);
    screen.sent(2);
    screen.answer(&answer(1));
    assert_that!(screen.phase()).is_equal_to(Phase::Searching);
    screen.answer(&answer(2));
    assert_that!(screen.phase()).is_equal_to(Phase::Done);
    assert_that!(screen.hits().len()).is_equal_to(1);
}

#[test]
fn screen_reports_failed_and_offline_answers() {
    let mut screen = Screen::new(3);
    screen.sent(1);
    screen.answer(&Answer {
        ticket: 1,
        outcome: Err(Phase::Offline),
    });
    assert_that!(screen.phase()).is_equal_to(Phase::Offline);
    screen.sent(2);
    screen.answer(&Answer {
        ticket: 2,
        outcome: Err(Phase::Failed),
    });
    assert_that!(screen.phase()).is_equal_to(Phase::Failed);
    screen.sent(3);
    screen.offline();
    assert_that!(screen.phase()).is_equal_to(Phase::Offline);
    screen.answer(&answer(3));
    assert_that!(screen.phase()).is_equal_to(Phase::Offline);
}

// Regression (t-454): a search without a trusted time said « La recherche
// n'a pas abouti » instead of asking for the time.
#[test]
fn screen_reports_no_time_answer() {
    let mut screen = Screen::new(3);
    screen.sent(1);
    screen.answer(&Answer {
        ticket: 1,
        outcome: Err(Phase::NoTime),
    });
    assert_that!(screen.phase()).is_equal_to(Phase::NoTime);
}

#[test]
fn screen_times_out_unanswered_query() {
    let mut screen = Screen::new(3);
    screen.sent(1);
    for _ in 0..3 {
        screen.tick();
    }
    assert_that!(screen.phase()).is_equal_to(Phase::Searching);
    screen.tick();
    assert_that!(screen.phase()).is_equal_to(Phase::Failed);
}

#[test]
fn screen_marks_followed_feed() {
    let mut screen = Screen::new(3);
    screen.sent(1);
    screen.answer(&answer(1));
    screen.followed(&feed(2));
    assert_that!(screen.hits()[0].followed).is_false();
    screen.followed(&feed(1));
    assert_that!(screen.hits()[0].followed).is_true();
}

#[test]
fn show_of_reads_uuid() {
    assert_that!(show_of(&feed(1)).map(|u| u.to_vec()))
        .is_equal_to(Some(b"c361798b-d6e3-4282-ba0a-000000000001".to_vec()));
    assert_that!(show_of("https://evil.example/rss/x")).is_none();
}
