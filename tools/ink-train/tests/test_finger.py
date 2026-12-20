"""Tests for the finger test set reader."""

from pathlib import Path

import numpy as np
import pytest

from ink_train import finger

RUST_FIXTURE = Path(__file__).resolve().parents[3] / "crates/theo-ink/tests/fixtures/record.txt"


def _log(tmp_path, *lines: str) -> Path:
    path = tmp_path / "theo.log"
    path.write_text("".join(line + "\n" for line in lines))
    return path


def test_finger_parses_rust_fixture(tmp_path):
    line = RUST_FIXTURE.read_text().strip()
    samples = finger.load(_log(tmp_path, "INFO [ink] " + line))
    assert len(samples) == 1
    s = samples[0]
    assert (s.label, s.char, s.writer, s.source) == ("t", "t", "finger_w3", "finger")
    assert [len(p) for p in s.strokes] == [5, 3]
    np.testing.assert_allclose(s.strokes[0][0], [0.45, 0.1])


def test_finger_parses_serial_monitor_line(tmp_path):
    # Regression (t-403): a session outgrows the rotating `/theo.log`, so the
    # finger set comes from the serial monitor, whose lines read `INFO - ink`.
    line = RUST_FIXTURE.read_text().strip()
    samples = finger.load(_log(tmp_path, "INFO - " + line))
    assert [(s.char, s.writer) for s in samples] == [("t", "finger_w3")]


def test_finger_reassembles_split_stroke(tmp_path):
    log = _log(
        tmp_path,
        "INFO [ink] ink w=1 c=3d p=1/3 s=100,500,0;200,500,10;",
        "INFO [ink] ink w=1 c=3d p=2/3 s=300,500,20|100,600,100;",
        "INFO [ink] ink w=1 c=3d p=3/3 s=300,600,120",
    )
    [s] = finger.load(log)
    assert (s.label, s.char) == ("=", "=")
    assert [len(p) for p in s.strokes] == [3, 2]


def test_finger_ignores_other_lines(tmp_path):
    log = _log(
        tmp_path,
        "INFO [theo] boot",
        "WARN [wifi] ink w=nonsense",
        "INFO [ink] ink w=2 c=2c p=1/1 s=500,900,0;490,950,10",
        "ERROR [ink] ink record not written: record line length too short",
    )
    [s] = finger.load(log)
    assert (s.label, s.char, s.writer) == ("tick", ",", "finger_w2")


def test_finger_rejects_oversized_record(tmp_path):
    points = ";".join("500,500,0" for _ in range(8000))
    with pytest.raises(finger.FingerError, match="64 KB"):
        finger.load(_log(tmp_path, f"INFO [ink] ink w=1 c=61 p=1/1 s={points}"))


def test_finger_rejects_duplicate_part(tmp_path):
    log = _log(
        tmp_path,
        "INFO [ink] ink w=1 c=61 p=1/2 s=100,100,0;",
        "INFO [ink] ink w=1 c=61 p=1/2 s=100,100,0;",
        "INFO [ink] ink w=1 c=61 p=2/2 s=200,200,10",
    )
    with pytest.raises(finger.FingerError, match="part"):
        finger.load(log)


def test_finger_rejects_missing_part(tmp_path):
    log = _log(
        tmp_path,
        "INFO [ink] ink w=1 c=61 p=1/2 s=100,100,0;",
        "INFO [ink] ink w=1 c=62 p=1/1 s=200,200,10",
    )
    with pytest.raises(finger.FingerError, match="part"):
        finger.load(log)


def test_finger_rejects_too_many_parts(tmp_path):
    with pytest.raises(finger.FingerError, match="64"):
        finger.load(_log(tmp_path, "INFO [ink] ink w=1 c=61 p=1/65 s=1,1,0;"))


def test_finger_rejects_coordinates_out_of_range(tmp_path):
    with pytest.raises(finger.FingerError, match="0..1000"):
        finger.load(_log(tmp_path, "INFO [ink] ink w=1 c=61 p=1/1 s=1001,5,0"))


def test_finger_rejects_oversized_log(tmp_path, monkeypatch):
    monkeypatch.setattr(finger, "MAX_LOG", 10)
    with pytest.raises(finger.FingerError, match="log"):
        finger.load(_log(tmp_path, "INFO [theo] boot sequence"))


def test_finger_skips_samples_listed_beside_the_log(tmp_path):
    # Regression (t-403): the 600 ms pause cut some characters in two (a `;`
    # kept only its dot, the comma went to the next prompt); those records are
    # listed in `<log>.excluded` by writer, character and occurrence.
    log = _log(
        tmp_path,
        "INFO - ink w=2 c=3b p=1/1 s=500,500,0",
        "INFO - ink w=2 c=3b p=1/1 s=500,500,0|500,600,300;490,650,320",
        "INFO - ink w=2 c=75 p=1/1 s=500,700,0;495,710,20",
        "INFO - ink w=3 c=3b p=1/1 s=500,500,0",
    )
    log.with_suffix(".excluded").write_text(
        "# writer char occurrence  reason\n"
        "w=2 c=3b n=1  dot only\n"
        "w=2 c=75 n=1  comma of the previous ;\n"
    )
    samples = finger.load(log)
    assert [(s.writer, s.char, len(s.strokes)) for s in samples] == [
        ("finger_w2", ";", 2),
        ("finger_w3", ";", 1),
    ]


def test_finger_rejects_an_exclusion_that_matches_nothing(tmp_path):
    log = _log(tmp_path, "INFO - ink w=2 c=3b p=1/1 s=500,500,0")
    log.with_suffix(".excluded").write_text("w=2 c=3b n=2  stale\n")
    with pytest.raises(finger.FingerError, match="w=2 c=3b n=2"):
        finger.load(log)


def test_finger_rejects_a_malformed_exclusion(tmp_path):
    log = _log(tmp_path, "INFO - ink w=2 c=3b p=1/1 s=500,500,0")
    log.with_suffix(".excluded").write_text("w=2 ; first\n")
    with pytest.raises(finger.FingerError, match="excluded line 1"):
        finger.load(log)
