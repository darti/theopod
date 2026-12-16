use std::prelude::rust_2024::*;

use speculoos::prelude::*;

use super::*;

#[test]
fn remove_middle_element_keeps_order_and_returns_it() {
    let mut vec: heapless::Vec<u8, 4> = heapless::Vec::new();
    vec.extend_from_slice(&[1, 2, 3]).expect("fits");

    assert_that!(remove(&mut vec, 1)).is_equal_to(2);
    assert_that!(vec.as_slice()).is_equal_to([1_u8, 3].as_slice());
}

#[test]
fn remove_then_push_reuses_the_wiped_slot() {
    let mut vec: heapless::Vec<u8, 2> = heapless::Vec::new();
    vec.extend_from_slice(&[7, 8]).expect("fits");
    assert_that!(remove(&mut vec, 0)).is_equal_to(7);

    assert_that!(vec.push(9)).is_equal_to(Ok(()));
    assert_that!(vec.as_slice()).is_equal_to([8_u8, 9].as_slice());
}
