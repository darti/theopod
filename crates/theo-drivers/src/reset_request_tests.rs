// Regression (t-445): a factory reset wipes the pod, so only the exact
// request may read as one; anything RTC fast RAM can hold otherwise is no
// request.
use super::reset_count::encode_resets;
use super::reset_request::{encode_reset_request, is_reset_request};

#[test]
fn is_reset_request_encoded_pair_is_true() {
    assert!(is_reset_request(encode_reset_request()));
}

#[test]
fn is_reset_request_zeros_is_false() {
    assert!(!is_reset_request([0, 0]));
}

#[test]
fn is_reset_request_ones_is_false() {
    assert!(!is_reset_request([u32::MAX, u32::MAX]));
}

#[test]
fn is_reset_request_magic_alone_is_false() {
    let [magic, _] = encode_reset_request();
    assert!(!is_reset_request([magic, 0]));
    assert!(!is_reset_request([magic, magic]));
}

#[test]
fn is_reset_request_wrong_complement_is_false() {
    let [magic, check] = encode_reset_request();
    assert!(!is_reset_request([magic, check ^ 1]));
}

#[test]
fn is_reset_request_swapped_pair_is_false() {
    let [magic, check] = encode_reset_request();
    assert!(!is_reset_request([check, magic]));
}

#[test]
fn is_reset_request_reboot_count_is_false() {
    for count in [0, 1, 2, 3, u32::MAX] {
        assert!(!is_reset_request(encode_resets(count)));
    }
}
