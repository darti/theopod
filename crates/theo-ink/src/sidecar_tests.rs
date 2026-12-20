//! The model sidecar (`model/ink.json`) as the Python exporter wrote it.

use serde_json::Value;
use speculoos::prelude::*;
use std::vec::Vec;

pub(crate) fn sidecar() -> Value {
    serde_json::from_str(include_str!("../model/ink.json")).unwrap_or(Value::Null)
}

pub(crate) fn mode_indices(key: &str) -> Vec<usize> {
    sidecar()["modes"][key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_u64)
                .map(|i| i as usize)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn sidecar_parses_with_65_classes() {
    let classes = sidecar()["classes"].as_array().map(Vec::len);
    assert_that!(classes).is_equal_to(Some(65));
}
