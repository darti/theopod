"""Tests for the training split."""

import numpy as np
import pytest

from ink_train import train
from ink_train.sample import Sample


def test_split_has_no_writer_overlap():
    stroke = (np.zeros((2, 2), dtype=np.float32),)
    writers = [f"UJI_W{i:02d}" for i in range(1, 17)] + [f"UPV_W{i:02d}" for i in range(17, 61)]
    samples = [Sample("a", w, stroke, src, "a") for w in writers for src in ("uji", "synth")]
    samples += [Sample("b", "HASY_7", (), "hasy", "b", np.zeros((28, 28), np.uint8))]
    fit, held = train.split(samples)
    fit_writers = {s.writer for s in fit}
    held_writers = {s.writer for s in held}
    assert not fit_writers & held_writers
    assert held_writers == set(train.HELD_OUT)
    assert len(train.HELD_OUT) == 10
    assert len(fit) + len(held) == len(samples)


def _pool(value: int, n: int) -> np.ndarray:
    return np.full((n, 28, 28), value, np.uint8)


def test_finger_samples_refuse_gate_writer(tmp_path):
    log = tmp_path / "ink-collect.log"
    log.write_text("INFO - ink w=3 c=61 p=1/1 s=1,1,0;2,2,10\n")
    with pytest.raises(ValueError, match="gate"):
        train.finger_samples(log, "1,3")


def test_finger_samples_keep_only_named_writers(tmp_path):
    log = tmp_path / "ink-collect.log"
    log.write_text(
        "INFO - ink w=1 c=61 p=1/1 s=1,1,0;2,2,10\n"
        "INFO - ink w=2 c=62 p=1/1 s=1,1,0;2,2,10\n"
        "INFO - ink w=3 c=63 p=1/1 s=1,1,0;2,2,10\n"
    )
    assert [s.writer for s in train.finger_samples(log, "2")] == ["finger_w2"]


def test_epoch_draws_finger_share_from_finger_pool():
    pools = {0: [_pool(1, 5), _pool(2, 5), _pool(3, 5)]}
    x, y = train._epoch(pools, np.random.default_rng(0))
    drawn = x[:, 0, 0]
    assert len(drawn) == train.PER_CLASS
    assert (drawn == 3).sum() == round(train.PER_CLASS * train.FINGER_SHARE)
    assert set(y) == {0}


def test_epoch_without_finger_pool_keeps_stroke_share():
    empty = np.zeros((0, 28, 28), np.uint8)
    pools = {0: [_pool(1, 5), _pool(2, 5), empty]}
    x, _ = train._epoch(pools, np.random.default_rng(0))
    drawn = x[:, 0, 0]
    assert (drawn == 1).sum() == round(train.PER_CLASS * train.STROKE_SHARE)
    assert (drawn == 2).sum() == train.PER_CLASS - (drawn == 1).sum()


def test_main_creates_the_output_directory_before_training(tmp_path, monkeypatch):
    # Regression (t-403): a missing --out directory failed the export after a
    # full hour of training; it is now made before any work.
    class Stop(Exception):
        pass

    def stop(_):
        raise Stop

    monkeypatch.setattr(train.datasets, "fetch", stop)
    out = tmp_path / "new" / "model"
    with pytest.raises(Stop):
        train.main(["--out", str(out)])
    assert out.is_dir()
