"""HASYv2 loader: the ASCII symbols among its 369 LaTeX classes."""

import csv
from pathlib import Path

import numpy as np

from . import geometry
from .sample import Sample

CLASSES: dict[str, tuple[str, str]] = {
    r"\ast": ("*", "*"),
    r"\backslash": ("\\", "\\"),
    r"\setminus": ("\\", "\\"),
    r"\{": ("{", "{"),
    r"\}": ("}", "}"),
    r"\#": ("#", "#"),
    r"\&": ("&", "&"),
    r"\%": ("%", "%"),
    r"\$": ("$", "$"),
    r"\sim": ("~", "~"),
    r"\wedge": ("^", "^"),
    r"\mid": ("|", "|"),
    r"\langle": ("<", "<"),
    r"\rangle": (">", ">"),
    "|": ("|", "|"),
    "/": ("/", "/"),
    "[": ("[", "["),
    "]": ("]", "]"),
    "<": ("<", "<"),
    ">": (">", ">"),
    "+": ("+", "+"),
    "=": ("=", "="),
    "(": ("(", "("),
    ")": (")", ")"),
    "!": ("!", "!"),
    "?": ("?", "?"),
    ";": (";", ";"),
    ":": (":", ":"),
    "@": ("@", "@"),
    "-": ("dash", "-"),
}
"""HASYv2 LaTeX name -> (class, character); names absent from HASYv2 are harmless."""
PLACED = "placed.npz"


def _decode(paths: list[Path]) -> np.ndarray:
    import tensorflow as tf

    out = np.empty((len(paths), 32, 32), dtype=np.uint8)
    for i, p in enumerate(paths):
        grey = tf.io.decode_png(tf.io.read_file(str(p)), channels=1).numpy()[..., 0]
        out[i] = 255 - grey  # black ink on white -> ink high
    return out


def load(path: Path) -> list[Sample]:
    """Loads the mapped HASYv2 classes from the extracted archive directory."""
    path = Path(path)
    cache = path / PLACED
    if not cache.exists():
        rows = []
        with open(path / "hasy-data-labels.csv", newline="", encoding="utf-8") as f:
            for row in csv.DictReader(f):
                if row["latex"] in CLASSES:
                    rows.append((row["path"], row["latex"], row["user_id"]))
        images, keep = geometry.place(_decode([path / p for p, _, _ in rows]))
        rows = [r for r, k in zip(rows, keep, strict=True) if k]
        np.savez(
            cache,
            images=images,
            latex=np.array([r[1] for r in rows]),
            writers=np.array([r[2] for r in rows]),
        )
    with np.load(cache, allow_pickle=False) as data:
        images, latex, writers = data["images"], data["latex"], data["writers"]
    return [
        Sample(CLASSES[name][0], f"HASY_{w}", (), "hasy", CLASSES[name][1], img)
        for img, name, w in zip(images, latex, writers, strict=True)
    ]
