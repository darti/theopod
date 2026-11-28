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
