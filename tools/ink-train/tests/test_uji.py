"""Tests for the UJI Pen Characters v2 loader."""

from pathlib import Path

import numpy as np

from ink_train import uji

FIXTURE = Path(__file__).parent / "fixtures" / "uji_two_words.txt"


def _parse(body: str):
    return uji.parse("// UJI: 100 units per millimetre\n" + body)


def test_uji_parses_two_word_blocks():
    samples = uji.load(FIXTURE)
    assert [s.label for s in samples] == ["a", "i"]
    assert [s.writer for s in samples] == ["UJI_W01", "UJI_W01"]
    assert [len(s.strokes) for s in samples] == [1, 2]
    assert [len(st) for st in samples[1].strokes] == [3, 1]
    for s in samples:
        assert s.source == "uji"
        for stroke in s.strokes:
            assert stroke.shape[1] == 2
            assert np.all((stroke >= 0.0) & (stroke <= 1.0))


def test_uji_drops_accented_letters():
    body = "".join(
        f"WORD {c} trn_UJI_W02-01\n  NUMSTROKES 1\n  POINTS 2 # 0 0 10 10\n"
        for c in ["á", "Ñ", "ü", "¿", "¡", "ª", "º", "€", "B"]
    )
    samples = _parse(body)
    assert [(s.label, s.char) for s in samples] == [("b", "b")]


def test_uji_maps_comma_to_tick():
    body = "".join(
        f"WORD {c} tst_UPV_W03-02\n  NUMSTROKES 1\n  POINTS 2 # 0 0 10 30\n"
        for c in [",", "'", ".", "-"]
    )
    samples = _parse(body)
    assert [(s.label, s.char) for s in samples] == [
        ("tick", ","),
        ("tick", "'"),
        ("dot", "."),
        ("dash", "-"),
    ]
    assert {s.writer for s in samples} == {"UPV_W03"}


def test_uji_keeps_baseline_position():
    # Regression (t-406): per-sample fitting erased the position the
    # comma/apostrophe and dot rules read.
    body = "".join(
        f"WORD {c} trn_UJI_W04-01\n  NUMSTROKES 1\n  POINTS 2 # {x0} {y0} {x1} {y1}\n"
        for c, x0, y0, x1, y1 in [
            ("a", 200, 800, 700, 1300),
            ("A", 200, 600, 700, 1300),
            ("'", 300, 200, 330, 450),
            (",", 300, 950, 330, 1330),
            (".", 400, 1280, 420, 1300),
        ]
    )
    by_char = {s.char: s for s in _parse(body)}
    bottom = lambda s: max(float(p[:, 1].max()) for p in s.strokes)
    centre = lambda s: float(np.concatenate(s.strokes)[:, 1].mean())
    side = lambda s: float(np.ptp(np.concatenate(s.strokes), axis=0).max())
    assert abs(bottom(by_char["a"]) - 0.75) < 0.01
    assert centre(by_char["'"]) < 0.6 < centre(by_char[","])
    assert side(by_char["."]) < 0.06
