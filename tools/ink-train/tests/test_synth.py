"""Tests for the synthesised symbols."""

import numpy as np

from ink_train import synth
from ink_train.sample import Sample

BASELINE = 0.75


def _sample(label: str, char: str, points, writer: str = "UJI_W01") -> Sample:
    return Sample(label, writer, (np.array(points, dtype=np.float32),), "uji", char)


def _sources():
    dash = [[0.3, 0.5], [0.5, 0.51], [0.7, 0.5]]
    dot = [[0.5, 0.5], [0.505, 0.505]]
    tick = [[0.5, 0.45], [0.49, 0.5], [0.48, 0.55]]
    return [
        _sample("dash", "-", dash),
        _sample("dash", "-", dash, "UJI_W02"),
        _sample("dot", ".", dot),
        _sample("tick", "'", tick),
    ]


def test_synth_equals_has_two_strokes():
    made = synth.make(_sources(), np.random.default_rng(0))
    equals = [s for s in made if s.label == "="]
    assert equals
    for s in equals:
        assert len(s.strokes) == 2
        assert s.source == "synth"
    # Both bars come from the same writer, so writer splits stay clean.
    assert {s.writer for s in equals} == {"UJI_W01", "UJI_W02"}


def test_synth_underscore_is_below_baseline():
    made = synth.make(_sources(), np.random.default_rng(0))
    underscores = [s for s in made if s.char == "_"]
    assert underscores
    for s in underscores:
        assert s.label == "dash"
        ys = np.concatenate([st[:, 1] for st in s.strokes])
        assert ys.min() > BASELINE
        assert ys.max() <= 1.0
