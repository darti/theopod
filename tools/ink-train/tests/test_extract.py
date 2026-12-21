"""Tests for appending a collection session to the finger samples."""

import pytest

from ink_train import extract, finger


def _write(path, *lines):
    path.write_text("".join(line + "\n" for line in lines))
    return path


def test_extract_keeps_only_ink_records(tmp_path):
    session = _write(
        tmp_path / "session.log",
        "INFO - wifi: connected to secret-ssid",
        "INFO - ink w=4 c=61 p=1/1 s=100,100,0;200,200,10",
        "INFO - ink w=4 c=62 p=1/2 s=100,100,0;",
        "INFO - ink w=4 c=62 p=2/2 s=200,200,10",
    )
    data = _write(tmp_path / "finger.log", "INFO - ink w=1 c=30 p=1/1 s=1,1,0")
    assert extract.append(session, data) == {4: 2}
    text = data.read_text()
    assert "wifi" not in text
    assert [(s.writer, s.char) for s in finger.load(data)] == [
        ("finger_w1", "0"),
        ("finger_w4", "a"),
        ("finger_w4", "b"),
    ]


def test_extract_applies_redo(tmp_path):
    # Regression (t-436): `Refaire` logs `ink undo w=N`; the character
    # recorded just before it is dropped, all of its parts.
    session = _write(
        tmp_path / "session.log",
        "INFO - ink w=4 c=61 p=1/1 s=100,100,0",
        "INFO - ink w=4 c=62 p=1/2 s=100,100,0;",
        "INFO - ink w=4 c=62 p=2/2 s=200,200,10",
        "INFO - ink undo w=4",
        "INFO - ink w=4 c=62 p=1/1 s=300,300,0",
    )
    data = tmp_path / "finger.log"
    assert extract.append(session, data) == {4: 2}
    [a, b] = finger.load(data)
    assert (a.char, b.char) == ("a", "b")
    assert b.strokes[0][0][0] == pytest.approx(0.3)


def test_extract_ignores_redo_with_nothing_recorded(tmp_path):
    session = _write(
        tmp_path / "session.log",
        "INFO - ink undo w=4",
        "INFO - ink w=4 c=61 p=1/1 s=100,100,0",
    )
    assert extract.append(session, tmp_path / "finger.log") == {4: 1}


def test_extract_refuses_writer_already_in_data(tmp_path):
    session = _write(tmp_path / "session.log", "INFO - ink w=2 c=61 p=1/1 s=1,1,0")
    data = _write(tmp_path / "finger.log", "INFO - ink w=2 c=30 p=1/1 s=1,1,0")
    with pytest.raises(extract.ExtractError, match="writer 2"):
        extract.append(session, data)
    assert data.read_text().count("\n") == 1


def test_extract_refuses_broken_session_without_writing(tmp_path):
    session = _write(tmp_path / "session.log", "INFO - ink w=5 c=61 p=1/2 s=1,1,0;")
    data = tmp_path / "finger.log"
    with pytest.raises(finger.FingerError):
        extract.append(session, data)
    assert not data.exists()


def test_extract_refuses_empty_session(tmp_path):
    session = _write(tmp_path / "session.log", "INFO - boot")
    with pytest.raises(extract.ExtractError, match="no ink"):
        extract.append(session, tmp_path / "finger.log")


def test_extract_latest_session_takes_the_newest_name(tmp_path):
    # Regression (t-436): sessions are named by their start time, so the
    # newest is the last name, whatever the files' modification times.
    for name in ("20261220-101500.log", "20261221-090000.log", "20261220-235959.log"):
        _write(tmp_path / name, "INFO - boot")
    _write(tmp_path / "notes.txt", "not a session")
    assert extract.latest_session(tmp_path) == tmp_path / "20261221-090000.log"


def test_extract_latest_session_without_any_fails(tmp_path):
    with pytest.raises(extract.ExtractError, match="no session"):
        extract.latest_session(tmp_path / "missing")


def test_extract_main_without_argument_takes_the_latest_session(tmp_path, monkeypatch):
    sessions = tmp_path / "sessions"
    sessions.mkdir()
    _write(sessions / "20261220-101500.log", "INFO - ink w=5 c=61 p=1/1 s=1,1,0;2,2,10")
    _write(sessions / "20261221-090000.log", "INFO - ink w=6 c=61 p=1/1 s=1,1,0;2,2,10")
    data = _write(tmp_path / "finger.log", "INFO - ink w=1 c=30 p=1/1 s=1,1,0")
    monkeypatch.setattr(extract, "SESSIONS", sessions)
    monkeypatch.setattr(extract, "DATA", data)
    assert extract.main([]) == 0
    assert {s.writer for s in finger.load(data)} == {"finger_w1", "finger_w6"}


def test_extract_confusions_session_adds_to_known_writer(tmp_path):
    # `just ink-confusions` (t-457) asks a known writer again for the
    # characters the model mixes up; `ink seen` lines are not samples.
    session = _write(
        tmp_path / "session.log",
        "INFO - ink confusions w=2",
        "INFO - ink w=2 c=6c p=1/1 s=100,100,0;200,200,10",
        "INFO - ink seen w=2 c=6c r=69",
    )
    data = _write(tmp_path / "finger.log", "INFO - ink w=2 c=30 p=1/1 s=1,1,0")
    assert extract.append(session, data) == {2: 1}
    assert [(s.writer, s.char) for s in finger.load(data)] == [
        ("finger_w2", "0"),
        ("finger_w2", "l"),
    ]


def test_extract_confusions_session_refuses_gate_writer(tmp_path):
    session = _write(
        tmp_path / "session.log",
        "INFO - ink confusions w=3",
        "INFO - ink w=3 c=6c p=1/1 s=100,100,0",
    )
    data = _write(tmp_path / "finger.log", "INFO - ink w=3 c=30 p=1/1 s=1,1,0")
    with pytest.raises(extract.ExtractError, match="gate"):
        extract.append(session, data)
    assert len(finger.load(data)) == 1


def test_extract_confusions_marker_only_opens_its_writer(tmp_path):
    session = _write(
        tmp_path / "session.log",
        "INFO - ink confusions w=2",
        "INFO - ink w=4 c=6c p=1/1 s=100,100,0",
    )
    data = _write(tmp_path / "finger.log", "INFO - ink w=4 c=30 p=1/1 s=1,1,0")
    with pytest.raises(extract.ExtractError, match="already in"):
        extract.append(session, data)


def test_extract_confusions_session_refuses_a_session_already_in_data(tmp_path):
    # Regression (t-457): the confusions marker lifts the writer clash, so
    # extracting the same session twice would append its samples twice.
    session = _write(
        tmp_path / "session.log",
        "INFO - ink confusions w=2",
        "INFO - ink w=2 c=6c p=1/1 s=100,100,0;200,200,10",
    )
    data = _write(tmp_path / "finger.log", "INFO - ink w=2 c=30 p=1/1 s=1,1,0")
    extract.append(session, data)
    with pytest.raises(extract.ExtractError, match="already extracted"):
        extract.append(session, data)
    assert len(finger.load(data)) == 2
