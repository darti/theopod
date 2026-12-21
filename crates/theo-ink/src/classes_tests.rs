use crate::sidecar_tests::{mode_indices, sidecar};
use crate::{CLASS_COUNT, Class, Mode};
use speculoos::prelude::*;
use std::string::String;
use std::vec::Vec;

#[test]
fn class_all_matches_sidecar_order() {
    let expected: Vec<String> = sidecar()["classes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let names: Vec<String> = Class::ALL.iter().map(|c| String::from(c.name())).collect();
    assert_that!(names).is_equal_to(expected);
}

#[test]
fn class_modes_match_sidecar_modes() {
    for (mode, key) in [
        (Mode::Letters, "abc"),
        (Mode::Digits, "123"),
        (Mode::Symbols, "sym"),
    ] {
        let indices: Vec<usize> = mode.classes().iter().map(|c| c.index()).collect();
        assert_that!(indices).is_equal_to(mode_indices(key));
    }
}

#[test]
fn class_index_round_trips() {
    for (i, class) in Class::ALL.iter().enumerate() {
        assert_that!(class.index()).is_equal_to(i);
        assert_that!(Class::from_index(i)).is_equal_to(Some(*class));
    }
    assert_that!(Class::from_index(CLASS_COUNT)).is_none();
}

#[test]
fn class_merged_members_cover_68_characters() {
    let emitted: usize = Class::ALL.iter().map(|c| c.members().len()).sum();
    assert_that!(emitted).is_equal_to(68);
    assert_that!(Class::Tick.members()).is_equal_to(&["'", "`", ","][..]);
    assert_that!(Class::Dash.members()).is_equal_to(&["-", "_"][..]);
    assert_that!(Class::Dot.members()).is_equal_to(&["."][..]);
}

#[test]
fn mode_raw_round_trips() {
    for (mode, raw) in [(Mode::Letters, 0), (Mode::Digits, 1), (Mode::Symbols, 2)] {
        assert_that!(mode.to_raw()).is_equal_to(raw);
        assert_that!(Mode::from_raw(raw)).is_equal_to(Some(mode));
    }
}

#[test]
fn mode_from_raw_rejects_unknown() {
    assert_that!(Mode::from_raw(-1)).is_none();
    assert_that!(Mode::from_raw(3)).is_none();
}

#[test]
fn mode_of_finds_the_mode_typing_a_character() {
    assert_that!(Mode::of("l")).is_equal_to(Some(Mode::Letters));
    assert_that!(Mode::of("4")).is_equal_to(Some(Mode::Digits));
    assert_that!(Mode::of(",")).is_equal_to(Some(Mode::Symbols));
    assert_that!(Mode::of("_")).is_equal_to(Some(Mode::Symbols));
    assert_that!(Mode::of("L")).is_none();
}
