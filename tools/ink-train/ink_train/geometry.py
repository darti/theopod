"""Shared stroke geometry and image placement (mirrors `rasterise`)."""

import numpy as np

RASTER = 28
"""Side of the model input."""
FIT = 20
"""Side the character's bounding box is scaled into, as in `raster.rs`."""
INK = 32
"""Grey level from which an image pixel counts as ink for cropping."""


def bounds(strokes) -> tuple[np.ndarray, np.ndarray]:
    """Returns the min and max corners of all points."""
    points = np.concatenate(strokes)
    return points.min(axis=0), points.max(axis=0)


def fit(strokes, centre, size: float) -> tuple[np.ndarray, ...]:
    """Scales the strokes so the longer side is `size`, centred on `centre`."""
    lo, hi = bounds(strokes)
    side = float((hi - lo).max())
    scale = size / side if side > 0 else 0.0
    mid = (lo + hi) / 2
    c = np.asarray(centre, dtype=np.float32)
    return tuple(((s - mid) * scale + c).astype(np.float32) for s in strokes)


def into_box(strokes) -> tuple[np.ndarray, ...]:
    """Shrinks and shifts the strokes uniformly so every point is in 0..1."""
    lo, hi = bounds(strokes)
    side = float((hi - lo).max())
    scale = min(1.0, 1.0 / side) if side > 0 else 1.0
    mid = (lo + hi) / 2
    out = []
    for s in strokes:
        p = (s - mid) * scale
        out.append(p)
    lo2, hi2 = bounds(out)
    # Centre where the original centre was, clamped so the box fits.
    shift = np.clip(mid, -lo2, 1.0 - hi2)
    return tuple(np.clip(p + shift, 0.0, 1.0).astype(np.float32) for p in out)


def place(images: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Crops each image (ink high) to its ink box and places it like `rasterise`.

    Returns the placed `N x 28 x 28` uint8 images and a mask of the input
    images that had any ink (empty ones are left out of the result).
    """
    import tensorflow as tf

    images = np.asarray(images, dtype=np.uint8)
    n, h, w = images.shape
    ink = images >= INK
    keep = ink.any(axis=(1, 2))
    rows = ink.any(axis=2)[keep]
    cols = ink.any(axis=1)[keep]
    r0, r1 = rows.argmax(axis=1), h - 1 - rows[:, ::-1].argmax(axis=1)
    c0, c1 = cols.argmax(axis=1), w - 1 - cols[:, ::-1].argmax(axis=1)
    side = np.maximum(r1 - r0, c1 - c0) + 1
    cy, cx = (r0 + r1) / 2, (c0 + c1) / 2
    half = (side - 1) / 2
    boxes = np.stack(
        [(cy - half) / (h - 1), (cx - half) / (w - 1), (cy + half) / (h - 1), (cx + half) / (w - 1)],
        axis=1,
    ).astype(np.float32)
    kept = images[keep][..., None].astype(np.float32)
    out = np.zeros((len(kept), RASTER, RASTER), dtype=np.uint8)
    pad = (RASTER - FIT) // 2
    for start in range(0, len(kept), 8192):
        stop = start + 8192
        crops = tf.image.crop_and_resize(
            kept[start:stop],
            boxes[start:stop],
            tf.range(min(stop, len(kept)) - start),
            (FIT, FIT),
            extrapolation_value=0.0,
        ).numpy()[..., 0]
        out[start:stop, pad : pad + FIT, pad : pad + FIT] = np.clip(np.rint(crops), 0, 255)
    return out, keep
