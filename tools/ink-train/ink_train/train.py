"""Trains the handwriting CNN and exports it to `crates/theo-ink/model`.

`python -I -m ink_train.train` loads UJI, HASYv2 and EMNIST from `.cache`
(see `datasets`), holds out `HELD_OUT` writers, trains and writes
`ink.tflite`, `ink.json` and `probes.bin`. Stroke samples are rasterised
by `ink-raster raster`, the board's own code (`just ink-raster` first).
"""

import argparse
import json
import subprocess
import time
from collections import defaultdict
from collections.abc import Sequence
from pathlib import Path

import keras
import numpy as np

from . import augment, coverage, datasets, emnist, export, finger, hasy, synth, uji
from .classes import CLASSES, MODES
from .evaluate import INK_RASTER, ROOT
from .model import INPUT, build_model
from .sample import Sample

SEED = 0
HELD_OUT = (
    "UJI_W04", "UJI_W08", "UJI_W12", "UJI_W16", "UPV_W20",
    "UPV_W28", "UPV_W36", "UPV_W44", "UPV_W52", "UPV_W60",
)
"""UJI writers never trained on; the held-out set the export reports."""
MIN_COVERAGE = 120
STROKE_COPIES = 40
"""Augmented copies of every training stroke sample."""
IMAGE_COPIES = 8
"""Augmented copies of every HASYv2 image (EMNIST is used as is)."""
PER_CLASS = 2000
"""Rasters drawn per class and epoch."""
STROKE_SHARE = 0.9
"""Share drawn from stroke rasters (the board's domain) when a class also has images."""
EPOCHS = 30
BATCH = 128
LEARNING_RATE = 2e-3
WIDTHS = (16, 32, 48)
EXTRA_CONV = False
DROPOUT = 0.3
MAX_MODEL = 60 * 1024
PROBE_TRIES = 10
"""Candidate probes per class; the first that passes the margin rule is kept."""
OUT = ROOT / "crates/theo-ink/model"
GATE_WRITERS = ("finger_w3",)
"""Finger writers kept for the gate (t-410): never trained on."""
FINGER_COPIES = 200
"""Augmented copies of every finger training sample."""
FINGER_SHARE = 0.3
"""Share of each class drawn from finger rasters, when it has some."""


def split(samples: Sequence[Sample]) -> tuple[list[Sample], list[Sample]]:
    """Returns (fit, held-out): writers in `HELD_OUT` are held out entirely."""
    held = set(HELD_OUT)
    fit = [s for s in samples if s.writer not in held]
    return fit, [s for s in samples if s.writer in held]


def finger_samples(log: Path, writers: str) -> list[Sample]:
    """Returns the finger samples of `writers` ("1,2"); gate writers are refused."""
    wanted = {f"finger_w{int(w)}" for w in writers.split(",")}
    if gated := wanted & set(GATE_WRITERS):
        raise ValueError(f"{', '.join(sorted(gated))} is kept for the gate")
    return [s for s in finger.load(log) if s.writer in wanted]


def rasterise(samples: Sequence[Sample], binary: Path = INK_RASTER) -> np.ndarray:
    """Returns the board's rasters of stroke samples, (n, 28, 28) uint8."""
    lines = "".join(
        json.dumps({"strokes": [np.round(p, 4).tolist() for p in s.strokes]}) + "\n"
        for s in samples
    )
    out = subprocess.run(
        [str(binary), "raster"], input=lines.encode(), capture_output=True, check=True
    ).stdout
    return np.frombuffer(out, np.uint8).reshape(len(samples), INPUT, INPUT)


def _pools(fit: list[Sample], rng: np.random.Generator) -> dict[int, list[np.ndarray]]:
    """Returns per class index: [stroke rasters, image rasters, finger rasters]."""
    strokes = [s for s in fit if s.image is None]
    copies = []
    for s in strokes:
        n = FINGER_COPIES if s.source == "finger" else STROKE_COPIES
        copies += [s] + [augment.strokes(s, rng) for _ in range(n)]
    stroke_rasters = rasterise(copies)
    images, image_labels = [], []
    for s in fit:
        if s.image is None:
            continue
        images.append(s.image)
        image_labels.append(s.label)
        if s.source == "hasy":
            images += [augment.image(s.image, rng) for _ in range(IMAGE_COPIES)]
            image_labels += [s.label] * IMAGE_COPIES
    pools: dict[int, list[list[np.ndarray]]] = defaultdict(lambda: [[], [], []])
    for s, r in zip(copies, stroke_rasters, strict=True):
        pools[CLASSES.index(s.label)][2 if s.source == "finger" else 0].append(r)
    for label, r in zip(image_labels, images, strict=True):
        pools[CLASSES.index(label)][1].append(r)
    empty = np.zeros((0, INPUT, INPUT), np.uint8)
    return {c: [np.array(p) if p else empty for p in pair] for c, pair in pools.items()}


def _epoch(pools, rng: np.random.Generator) -> tuple[np.ndarray, np.ndarray]:
    xs, ys = [], []
    for c, (from_strokes, from_images, from_finger) in pools.items():
        n_finger = round(PER_CLASS * FINGER_SHARE) if len(from_finger) else 0
        rest = PER_CLASS - n_finger
        both = len(from_strokes) and len(from_images)
        n_strokes = round(rest * STROKE_SHARE) if both else rest * bool(len(from_strokes))
        n_images = rest - n_strokes if len(from_images) else 0
        if not len(from_strokes) and not len(from_images):
            n_finger = PER_CLASS
        for p, n in ((from_strokes, n_strokes), (from_images, n_images), (from_finger, n_finger)):
            if n:
                xs.append(p[rng.integers(len(p), size=n)])
                ys.append(np.full(n, c))
    order = rng.permutation(sum(map(len, ys)))
    return np.concatenate(xs)[order], np.concatenate(ys)[order]


def in_mode(probabilities: np.ndarray, labels: np.ndarray) -> tuple[float, float]:
    """Returns top-1 and top-3 with scores masked to each label's mode."""
    hit1 = hit3 = 0
    for p, y in zip(probabilities, labels, strict=True):
        mode = next(idx for idx in MODES.values() if y in idx)
        ranked = sorted(mode, key=lambda i: -p[i])
        hit1 += ranked[0] == y
        hit3 += y in ranked[:3]
    return hit1 / len(labels), hit3 / len(labels)


def _commit() -> str:
    return subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout.strip()


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--out", type=Path, default=OUT)
    parser.add_argument("--epochs", type=int, default=EPOCHS)
    parser.add_argument("--finger", type=Path, help="serial log from just ink-collect")
    parser.add_argument("--finger-writers", help="finger writers to train on, e.g. 1,2")
    args = parser.parse_args(argv)
    if bool(args.finger) != bool(args.finger_writers):
        parser.error("--finger and --finger-writers go together")
    args.out.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(SEED)
    keras.utils.set_random_seed(SEED)

    base = uji.load(datasets.fetch("uji"))
    samples = base + synth.make(base, rng)
    samples += hasy.load(datasets.fetch("hasy")) + emnist.load(datasets.fetch("emnist"))
    report = coverage.report(samples)
    coverage.check(report, minimum=MIN_COVERAGE)
    fit, held = split(samples)
    trained_fingers = []
    if args.finger:
        fit += finger_samples(args.finger.resolve(), args.finger_writers)
        trained_fingers = sorted({s.writer for s in fit if s.source == "finger"})
    held_uji = [s for s in held if s.source == "uji"]
    held_x = rasterise(held_uji)
    held_y = np.array([CLASSES.index(s.label) for s in held_uji])
    started = time.monotonic()
    pools = _pools(fit, rng)
    print(f"pools ready in {time.monotonic() - started:.0f} s")

    model = build_model(len(CLASSES), WIDTHS, EXTRA_CONV, DROPOUT)
    steps = args.epochs * (PER_CLASS * len(pools) // BATCH)
    schedule = keras.optimizers.schedules.CosineDecay(LEARNING_RATE, steps)
    model.compile(optimizer=keras.optimizers.Adam(schedule), loss="sparse_categorical_crossentropy")
    for epoch in range(args.epochs):
        x, y = _epoch(pools, rng)
        fitted = model.fit(x[..., None] / 255.0, y, batch_size=BATCH, epochs=1, verbose=0)
        loss = fitted.history["loss"][-1]
        top1, top3 = in_mode(model.predict(held_x[..., None] / 255.0, verbose=0), held_y)
        print(
            f"epoch {epoch + 1}: loss {loss:.3f} held-out in-mode top-1 {top1:.4f} top-3 {top3:.4f}",
            flush=True,
        )

    representative = _epoch(pools, rng)[0][:500]
    # One probe per class: held-out rasters, else training ones for classes
    # UJI lacks. No blank probe: a trained model's logits on an empty raster
    # are within a few steps of each other, so its argmax is not stable.
    probes, groups = [], []
    for c, name in enumerate(CLASSES):
        mine = held_x[held_y == c][:PROBE_TRIES]
        if not len(mine):
            mine = next(p for p in pools[c] if len(p))[:PROBE_TRIES]
        probes += list(mine)
        groups += [name] * len(mine)
    metrics = {
        "held_out_writers": list(HELD_OUT),
        "finger_writers_trained": trained_fingers,
        "keras_held_out": {"count": len(held_y), "top1": top1, "top3": top3},
        "coverage": report,
    }
    sources = {
        name: {"sha256": datasets.REGISTRY[name].sha256, "url": datasets.REGISTRY[name].url}
        for name in ("uji", "hasy", "emnist")
    }
    path = args.out / "ink.tflite"
    kept = export.export_tflite(
        model, representative, path, args.out / "ink.json", np.array(probes), _commit(),
        sources, metrics, groups,
    )
    size = path.stat().st_size
    print(f"wrote {path}: {size} bytes, {kept} probes kept for {len(set(groups))} groups")
    if size > MAX_MODEL:
        raise SystemExit(f"model over {MAX_MODEL} bytes")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
