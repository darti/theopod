"""Symbols UJI lacks, composed from one writer's own strokes.

`=` and `+` from dashes, `:` and `;` from dots and ticks, `"` from two
ticks, `_` (a dash below the baseline) and `` ` `` (a tick slanted the
other way). Each composite uses strokes of a single writer, so splits by
writer stay disjoint.
"""

from collections import defaultdict

import numpy as np

from . import geometry
from .sample import Sample

BASELINE = 0.75
COPIES = 2
"""Composites made per source sample."""


def _strokes_by(samples, label):
    pool = defaultdict(list)
    for s in samples:
        if s.label == label and s.strokes and s.source == "uji":
            pool[s.writer].append(s)
    return pool


def _pick(pool, writer, rng):
    group = pool.get(writer)
    return group[rng.integers(len(group))] if group else None


def _bar(sample, rng, cx, cy, width, height=0.06):
    """A dash stroke squeezed to `width` x at most `height`, centred."""
    lo, hi = geometry.bounds(sample.strokes)
    span = np.maximum(hi - lo, 1e-6)
    mid = (lo + hi) / 2
    h = min(height, float(span[1] / span[0]) * width)
    scale = np.array([width / span[0], h / span[1]], dtype=np.float32)
    jitter = rng.normal(0.0, 0.01, 2)
    return tuple(((s - mid) * scale + (cx, cy) + jitter).astype(np.float32) for s in sample.strokes)


def _mark(sample, rng, cx, cy, size):
    jitter = rng.normal(0.0, 0.01, 2)
    return geometry.fit(sample.strokes, (cx + jitter[0], cy + jitter[1]), size)


def _make(label, char, writer, strokes):
    return Sample(label, writer, geometry.into_box(strokes), "synth", char)


def make(samples: list[Sample], rng: np.random.Generator, copies: int = COPIES) -> list[Sample]:
    """Returns synthesised samples built from the stroke samples given."""
    dashes = _strokes_by(samples, "dash")
    dots = _strokes_by(samples, "dot")
    ticks = _strokes_by(samples, "tick")
    out = []
    for _ in range(copies):
        for writer, group in sorted(dashes.items()):
            for a in group:
                b = _pick(dashes, writer, rng)
                gap = rng.uniform(0.12, 0.22)
                w = rng.uniform(0.35, 0.6)
                out.append(
                    _make("=", "=", writer, _bar(a, rng, 0.5, 0.5 - gap / 2, w) + _bar(b, rng, 0.5, 0.5 + gap / 2, w))
                )
                vertical = tuple(p[:, ::-1].copy() for p in _bar(b, rng, 0.5, 0.5, w))
                out.append(_make("+", "+", writer, _bar(a, rng, 0.5, 0.5, w) + vertical))
                under = _bar(a, rng, 0.5, 0.0, rng.uniform(0.4, 0.7), 0.04)
                y = rng.uniform(BASELINE + 0.08, 0.93)
                out.append(
                    Sample("dash", writer, tuple(np.clip(p + (0.0, y), 0.0, 1.0) for p in under), "synth", "_")
                )
        for writer, group in sorted(dots.items()):
            for a in group:
                b = _pick(dots, writer, rng)
                gap = rng.uniform(0.2, 0.35)
                size = rng.uniform(0.02, 0.06)
                out.append(
                    _make(":", ":", writer, _mark(a, rng, 0.5, 0.5 - gap / 2, size) + _mark(b, rng, 0.5, 0.5 + gap / 2, size))
                )
                tick = _pick(ticks, writer, rng)
                if tick is not None:
                    out.append(
                        _make(
                            ";",
                            ";",
                            writer,
                            _mark(a, rng, 0.5, 0.5 - gap / 2, size) + _mark(tick, rng, 0.49, 0.5 + gap / 2 + 0.04, rng.uniform(0.1, 0.16)),
                        )
                    )
        for writer, group in sorted(ticks.items()):
            for a in group:
                b = _pick(ticks, writer, rng)
                size = rng.uniform(0.1, 0.18)
                gap = rng.uniform(0.08, 0.16)
                out.append(
                    _make('"', '"', writer, _mark(a, rng, 0.5 - gap / 2, 0.3, size) + _mark(b, rng, 0.5 + gap / 2, 0.3, size))
                )
                mirrored = tuple(np.stack([1.0 - p[:, 0], p[:, 1]], axis=1) for p in a.strokes)
                out.append(_make("tick", "`", writer, geometry.fit(mirrored, (0.5, 0.3), size)))
    return out
