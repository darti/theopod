"""Tests for the stroke and image augmentations."""

import numpy as np

from ink_train import augment
from ink_train.sample import Sample


def _wide() -> Sample:
    stroke = np.array([[0.0, 0.0], [0.5, 1.0], [1.0, 0.0]], dtype=np.float32)
    bar = np.array([[0.2, 0.5], [0.8, 0.5]], dtype=np.float32)
    return Sample("a", "UJI_W01", (stroke, bar), "uji", "a")


def test_augment_keeps_points_in_box():
    rng = np.random.default_rng(1)
    for _ in range(200):
        out = augment.strokes(_wide(), rng)
        assert len(out.strokes) == 2
        for stroke in out.strokes:
            assert len(stroke) >= 1
            assert np.all((stroke >= 0.0) & (stroke <= 1.0))


def test_augment_is_seed_reproducible():
    raster = np.zeros((28, 28), dtype=np.uint8)
    raster[4:24, 13:15] = 255
    a = augment.strokes(_wide(), np.random.default_rng(7))
    b = augment.strokes(_wide(), np.random.default_rng(7))
    for x, y in zip(a.strokes, b.strokes, strict=True):
        np.testing.assert_array_equal(x, y)
    i = augment.image(raster, np.random.default_rng(7))
    j = augment.image(raster, np.random.default_rng(7))
    np.testing.assert_array_equal(i, j)
    assert i.dtype == np.uint8 and i.shape == (28, 28)


def test_augment_varies_width_against_height(monkeypatch):
    # Regression (t-403): finger writers vary the width of a character far
    # more than the pen sets do (`m` 1.1-2.0 wide per unit of height).
    for name, value in (("ROTATION_DEG", 0.0), ("SHEAR", 0.0), ("JITTER", 0.0), ("DROP", 0.0)):
        monkeypatch.setattr(augment, name, value)
    square = np.array([[0.3, 0.3], [0.7, 0.3], [0.7, 0.7], [0.3, 0.7]], dtype=np.float32)
    sample = Sample("o", "UJI_W01", (square,), "uji", "o")
    rng = np.random.default_rng(3)
    ratios = []
    for _ in range(300):
        (p,) = augment.strokes(sample, rng).strokes
        w, h = np.ptp(p, axis=0)
        ratios.append(w / h)
    assert min(ratios) < 0.8 and max(ratios) > 1.25
    assert 1 / augment.ASPECT[1] - 1e-3 <= min(ratios) and max(ratios) <= augment.ASPECT[1] + 1e-3
