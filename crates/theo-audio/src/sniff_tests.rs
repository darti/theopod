use speculoos::prelude::*;

use crate::sniff::{Format, sniff};

#[test]
fn sniff_ftyp_returns_mp4() {
    assert_that!(sniff(b"\0\0\0\x20ftypM4A \0\0\0\0")).is_equal_to(Format::Mp4);
}

#[test]
fn sniff_id3_returns_mp3() {
    assert_that!(sniff(b"ID3\x04\0\0\0\0\0\0\0\0")).is_equal_to(Format::Mp3);
}

#[test]
fn sniff_mpeg_sync_returns_mp3() {
    assert_that!(sniff(&[0xFF, 0xFB, 0x90, 0x64, 0, 0, 0, 0, 0, 0, 0, 0])).is_equal_to(Format::Mp3);
}

#[test]
fn sniff_garbage_returns_unknown() {
    assert_that!(sniff(b"RIFF....WAVE")).is_equal_to(Format::Unknown);
    assert_that!(sniff(&[0xFF, 0x1F, 0, 0])).is_equal_to(Format::Unknown);
}

#[test]
fn sniff_short_input_returns_unknown() {
    assert_that!(sniff(b"")).is_equal_to(Format::Unknown);
    assert_that!(sniff(b"ID")).is_equal_to(Format::Unknown);
    assert_that!(sniff(&[0xFF])).is_equal_to(Format::Unknown);
}
