"""Tests for the gate metrics."""

import json

import pytest

from ink_train import evaluate


def _results(char, hits, top3_only=0, misses=0):
    other = "x" if char != "x" else "y"
    return (
        [(char, [char, other, "z"])] * hits
        + [(char, [other, char, "z"])] * top3_only
        + [(char, [other, "z", "w"])] * misses
    )


def test_evaluate_counts_in_mode_top1_top3():
    report = evaluate.report(_results("a", 8, 1, 1) + _results("7", 10))
    assert report["count"] == 20
    assert report["top1"] == 18 / 20
    assert report["top3"] == 19 / 20
    assert report["classes"]["a"] == {"count": 10, "top1": 0.8, "inconclusive": False}


def test_evaluate_flags_inconclusive_class():
    report = evaluate.report(_results("a", 10) + _results(",", 9))
    assert report["classes"][","]["inconclusive"] is True
    assert report["classes"]["a"]["inconclusive"] is False
    assert report["verdict"] == "INCONCLUSIVE"


def test_evaluate_gate_verdicts():
    assert evaluate.report(_results("a", 100) + _results("b", 10))["verdict"] == "PASS"
    # A conclusive class under 80 % fails even when the totals pass.
    weak = _results("a", 200) + _results("b", 7, 3)
    assert evaluate.report(weak)["verdict"] == "FAIL"
    assert evaluate.report(_results("a", 90, 0, 10))["verdict"] == "FAIL"


def test_evaluate_refuses_trained_finger_writer(tmp_path):
    log = tmp_path / "ink-collect.log"
    log.write_text("INFO - ink w=1 c=61 p=1/1 s=1,1,0;2,2,10\n")
    sidecar = tmp_path / "ink.json"
    sidecar.write_text(json.dumps({"metrics": {"finger_writers_trained": ["finger_w1"]}}))
    with pytest.raises(SystemExit, match="trained on"):
        evaluate.main(["--finger", str(log), "--writers", "1", "--sidecar", str(sidecar)])
