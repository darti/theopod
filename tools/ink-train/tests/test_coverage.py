"""Tests for the per-class coverage check."""

import numpy as np
import pytest

from ink_train import classes, coverage
from ink_train.sample import Sample


def _samples(label: str, n: int, source: str):
    stroke = np.zeros((1, 2), dtype=np.float32)
    return [Sample(label, "w", (stroke,), source, label) for _ in range(n)]


def test_coverage_fails_on_empty_class():
    samples = [s for c in classes.CLASSES if c != "~" for s in _samples(c, 3, "uji")]
    samples += _samples("a", 2, "emnist")
    report = coverage.report(samples)
    assert report["a"] == {"uji": 3, "emnist": 2}
    assert report["~"] == {}
    with pytest.raises(coverage.CoverageError, match="~"):
        coverage.check(report, minimum=3)
