"""Seeded augmentations for stroke and image samples."""

import dataclasses

import numpy as np

from . import geometry
from .sample import Sample

ROTATION_DEG = 15.0
SCALE = (0.75, 1.25)
SHEAR = 0.3
JITTER = 0.01
DROP = 0.3
ASPECT = (1 / 1.4, 1.4)
"""Width scale against height, log-uniform: finger widths vary widely (t-403)."""


def strokes(sample: Sample, rng: np.random.Generator) -> Sample:
    """Returns a randomly deformed copy of a stroke sample, kept in 0..1."""
    angle = np.deg2rad(rng.uniform(-ROTATION_DEG, ROTATION_DEG))
    scale = rng.uniform(*SCALE)
    shear = rng.uniform(-SHEAR, SHEAR)
    drop = rng.uniform(0.0, DROP)
    aspect = np.exp(rng.uniform(np.log(ASPECT[0]), np.log(ASPECT[1])))
    cos, sin = np.cos(angle), np.sin(angle)
    m = scale * np.array([[cos, -sin], [sin, cos]]) @ np.array([[1.0, shear], [0.0, 1.0]])
    m = m @ np.diag([aspect, 1.0])
    lo, hi = geometry.bounds(sample.strokes)
    mid = (lo + hi) / 2
    out = []
    for s in sample.strokes:
        p = (s - mid) @ m.T + mid + rng.normal(0.0, JITTER, s.shape)
        if len(p) > 2:
            inner = rng.random(len(p) - 2) >= drop
            p = p[np.concatenate([[True], inner, [True]])]
        out.append(p.astype(np.float32))
    return dataclasses.replace(sample, strokes=geometry.into_box(out))


def _affine(raster: np.ndarray, rng: np.random.Generator) -> np.ndarray:
    angle = np.deg2rad(rng.uniform(-ROTATION_DEG, ROTATION_DEG))
    scale = rng.uniform(0.9, 1.1)
    shear = rng.uniform(-SHEAR, SHEAR)
    cos, sin = np.cos(angle), np.sin(angle)
    m = scale * np.array([[cos, -sin], [sin, cos]]) @ np.array([[1.0, shear], [0.0, 1.0]])
    inv = np.linalg.inv(m)
    n = raster.shape[0]
    c = (n - 1) / 2
    ys, xs = np.mgrid[0:n, 0:n].astype(np.float64)
    src = np.stack([xs - c, ys - c], axis=-1) @ inv.T + c
    x, y = src[..., 0], src[..., 1]
    x0, y0 = np.floor(x).astype(int), np.floor(y).astype(int)
    fx, fy = x - x0, y - y0
    img = raster.astype(np.float64)

    def at(yy, xx):
        ok = (yy >= 0) & (yy < n) & (xx >= 0) & (xx < n)
        return np.where(ok, img[np.clip(yy, 0, n - 1), np.clip(xx, 0, n - 1)], 0.0)

    v = (
        at(y0, x0) * (1 - fx) * (1 - fy)
        + at(y0, x0 + 1) * fx * (1 - fy)
        + at(y0 + 1, x0) * (1 - fx) * fy
        + at(y0 + 1, x0 + 1) * fx * fy
    )
    return np.clip(np.rint(v), 0, 255).astype(np.uint8)


def _morph(raster: np.ndarray, op) -> np.ndarray:
    padded = np.pad(raster, 1)
    n = raster.shape[0]
    shifts = [padded[dy : dy + n, dx : dx + n] for dy in range(3) for dx in range(3)]
    return op(np.stack(shifts), axis=0).astype(np.uint8)


def image(raster: np.ndarray, rng: np.random.Generator) -> np.ndarray:
    """Returns a deformed copy of a 28x28 raster, thickened or thinned by 0-1 px."""
    out = _affine(raster, rng)
    match rng.integers(3):
        case 1:
            out = _morph(out, np.max)
        case 2:
            out = _morph(out, np.min)
    return out
