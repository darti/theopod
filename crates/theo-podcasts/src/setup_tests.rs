use super::*;
#[test]
fn setup_accepts_only_bounded_local_domain_commands_and_discards_overflow_line() {
    // Regression (t-110): oversized local setup input cannot execute a valid suffix or introduce generic feed support.
    assert!(matches!(
        parse("TIME 1793500000"),
        Ok(SetupCommand::Time(1793500000))
    ));
    assert!(parse("TIME 0").is_err());
    assert!(parse("FOLLOW https://example.com/rss").is_err());
    assert!(matches!(
        parse("READ 42"),
        Ok(SetupCommand::Read(crate::catalogue::EpisodeId(42)))
    ));
    let mut input = SetupInput::default();
    for _ in 0..600 {
        assert!(input.push(b'x').is_none());
    }
    for &byte in b"SYNC" {
        assert!(input.push(byte).is_none());
    }
    assert!(input.push(b'\n').unwrap().is_err());
    for &byte in b"SYNC" {
        assert!(input.push(byte).is_none());
    }
    assert!(matches!(input.push(b'\n').unwrap(), Ok(SetupCommand::Sync)));
}

#[test]
fn setup_parse_play_and_stop_returns_playback_commands() {
    assert!(matches!(parse("PLAY"), Ok(SetupCommand::Play(None))));
    assert!(matches!(
        parse("PLAY 7"),
        Ok(SetupCommand::Play(Some(crate::catalogue::EpisodeId(7))))
    ));
    assert!(matches!(parse(" STOP "), Ok(SetupCommand::Stop)));
}

#[test]
fn setup_parse_play_with_zero_or_junk_id_is_invalid() {
    assert!(parse("PLAY 0").is_err());
    assert!(parse("PLAY x").is_err());
    assert!(parse("PLAY -1").is_err());
    assert!(parse("STOP 1").is_err());
}

#[test]
fn setup_parse_vol_returns_the_percentage() {
    assert!(matches!(parse("VOL 0"), Ok(SetupCommand::Volume(0))));
    assert!(matches!(parse("VOL 61"), Ok(SetupCommand::Volume(61))));
    assert!(matches!(parse(" VOL 100 "), Ok(SetupCommand::Volume(100))));
}

#[test]
fn setup_parse_vol_out_of_range_or_missing_is_invalid() {
    for line in ["VOL", "VOL 101", "VOL 256", "VOL -1", "VOL x", "VOL 5 6"] {
        assert!(parse(line).is_err(), "{line}");
    }
}

/// Parses `line` as a `WIFI` command and returns its SSID and passphrase.
fn wifi_of(line: &str) -> Option<(std::string::String, std::string::String)> {
    match parse(line) {
        Ok(SetupCommand::Wifi { ssid, passphrase }) => {
            Some((ssid.as_str().into(), passphrase.expose().into()))
        }
        _ => None,
    }
}

#[test]
fn parse_wifi_ssid_with_spaces_splits_at_last_space() {
    assert_eq!(
        wifi_of("WIFI iPhone de Papa secret123"),
        Some(("iPhone de Papa".into(), "secret123".into()))
    );
}

#[test]
fn parse_wifi_my_net_takes_last_word_as_passphrase() {
    assert_eq!(
        wifi_of("WIFI My Net pass1234"),
        Some(("My Net".into(), "pass1234".into()))
    );
}

#[test]
fn parse_wifi_without_passphrase_is_invalid() {
    for line in ["WIFI", "WIFI ", "WIFI home", "WIFI home "] {
        assert!(matches!(parse(line), Err(InvalidSetup)), "{line:?}");
    }
}

#[test]
fn parse_wifi_short_passphrase_is_invalid() {
    assert!(matches!(parse("WIFI home short"), Err(InvalidSetup)));
}

#[test]
fn parse_wifi_33_byte_ssid_is_invalid() {
    let line = std::format!("WIFI {} secret123", "s".repeat(33));
    assert!(matches!(parse(&line), Err(InvalidSetup)));
}

#[test]
fn parse_wifi_max_length_line_fits() {
    let ssid = "s".repeat(32);
    let psk = "ab".repeat(32);
    let line = std::format!("WIFI {ssid} {psk}\n");
    let mut input = SetupInput::default();
    let mut result = None;
    for &byte in line.as_bytes() {
        result = input.push(byte).or(result);
    }
    match result {
        Some(Ok(SetupCommand::Wifi {
            ssid: s,
            passphrase,
        })) => {
            assert_eq!(s.as_str(), ssid);
            assert_eq!(passphrase.expose(), psk);
        }
        _ => panic!("max length WIFI line was not accepted"),
    }
}

#[test]
fn setup_input_wifi_line_is_zeroed_after_parse() {
    // Regression (t-342): the passphrase must not linger in the line buffer.
    for line in ["WIFI home secret123\n", "WIFI home short\n"] {
        let mut input = SetupInput::default();
        for &byte in line.as_bytes()[..line.len() - 1].iter() {
            assert!(input.push(byte).is_none());
        }
        let len = input.line.len();
        assert!(input.push(b'\n').is_some());
        assert_eq!(input.line.len(), 0);
        // SAFETY: the first `len` bytes were written before and stay
        // initialised in the backing array; only their value is read.
        unsafe { input.line.set_len(len) };
        assert!(input.line.iter().all(|&b| b == 0), "{line:?}");
    }
}

#[test]
fn setup_command_wifi_debug_does_not_show_passphrase() {
    let command = parse("WIFI home secret123").ok();
    let shown = std::format!("{command:?}");
    assert!(shown.contains("Wifi"), "{shown}");
    assert!(!shown.contains("secret123"), "{shown}");
}

#[test]
fn setup_invalid_wifi_line_reply_does_not_echo_passphrase() {
    // The line is invalid only because the SSID is 33 bytes long.
    let line = std::format!("WIFI {} secret123", "s".repeat(33));
    let shown = std::format!("{:?}", parse(&line).err());
    assert!(!shown.contains("secret123"), "{shown}");
    assert!(!shown.contains("ssss"), "{shown}");
}

#[test]
fn setup_parse_unfollow_takes_a_nonzero_show_id() {
    assert!(matches!(
        parse("UNFOLLOW 3"),
        Ok(SetupCommand::Unfollow(crate::catalogue::SubscriptionId(3)))
    ));
    assert!(parse("UNFOLLOW 0").is_err());
    assert!(parse("UNFOLLOW x").is_err());
    assert!(parse("UNFOLLOW").is_err());
}

#[test]
fn setup_parse_erase_takes_no_argument() {
    assert!(matches!(parse("ERASE"), Ok(SetupCommand::Erase)));
    assert!(matches!(parse("  ERASE\r"), Ok(SetupCommand::Erase)));
    assert!(parse("ERASE 1").is_err());
    assert!(parse("erase").is_err());
}

#[test]
fn setup_parses_search_query() {
    // Regression (t-343): the bench search takes the query after `SEARCH `.
    assert!(matches!(
        parse("SEARCH les odyssees"),
        Ok(SetupCommand::Search(query)) if query == "les odyssees"
    ));
    assert!(parse("SEARCH").is_err());
    assert!(parse("SEARCH    ").is_err());
    let long = std::format!("SEARCH {}", "a".repeat(65));
    assert!(parse(&long).is_err());
}

#[test]
fn setup_parse_download_takes_an_episode_id() {
    assert!(matches!(
        parse("DOWNLOAD 42"),
        Ok(SetupCommand::Download(crate::catalogue::EpisodeId(42)))
    ));
    assert!(parse("DOWNLOAD").is_err());
    assert!(parse("DOWNLOAD x").is_err());
    assert!(parse("DOWNLOAD 0").is_err());
}
