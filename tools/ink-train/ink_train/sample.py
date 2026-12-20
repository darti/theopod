"""One training character: pen strokes or a placed 28x28 image."""

from dataclasses import dataclass

import numpy as np


@dataclass(frozen=True)
class Sample:
    """A labelled character from one writer.

    Stroke sources (UJI, synthesis) carry `strokes`: arrays of box-relative
    `(x, y)` points in 0..1, y down, baseline at 0.75. Image sources (HASYv2,
    EMNIST) carry `image`, already placed like `rasterise` and no strokes.
    """

    label: str
    """Class name from `classes.CLASSES`."""
    writer: str
    """Writer id, unique across sources (for writer-disjoint splits)."""
    strokes: tuple[np.ndarray, ...]
    source: str
    """`uji`, `synth`, `hasy` or `emnist`."""
    char: str
    """The character written (a member of `label` for merged classes)."""
    image: np.ndarray | None = None
