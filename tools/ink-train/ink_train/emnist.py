"""EMNIST ByClass loader: letters (case folded) and digits."""

import gzip
from pathlib import Path

import numpy as np

from . import geometry
from .sample import Sample

PER_CLASS = 6000
"""Most samples kept per folded class (ByClass has ~700k, very skewed)."""
SEED = 0
PLACED = "placed.npz"


def _idx(path: Path) -> np.ndarray:
    with gzip.open(path, "rb") as f:
        data = f.read()
    dims = data[3]
    shape = tuple(int.from_bytes(data[4 + 4 * i : 8 + 4 * i], "big") for i in range(dims))
    return np.frombuffer(data, dtype=np.uint8, offset=4 + 4 * dims).reshape(shape)


def _mapping(path: Path) -> dict[int, str]:
    pairs = (line.split() for line in path.read_text(encoding="ascii").splitlines() if line.strip())
    return {int(i): chr(int(c)).lower() for i, c in pairs}


def _select(labels: np.ndarray, per_class: int) -> np.ndarray:
    rng = np.random.default_rng(SEED)
    order = rng.permutation(len(labels))
    picked = []
    for value in np.unique(labels):
        picked.append(order[labels[order] == value][:per_class])
    return np.sort(np.concatenate(picked))


def load(path: Path, per_class: int = PER_CLASS) -> list[Sample]:
    """Loads ByClass train and test from the extracted archive directory.

    EMNIST has no writer ids; every sample's writer is `emnist-train` or
    `emnist-test`, its own split.
    """
    path = Path(path)
    cache = path / f"{per_class}-{PLACED}"
    if not cache.exists():
        gz = path / "gzip"
        mapping = _mapping(gz / "emnist-byclass-mapping.txt")
        images, chars, writers = [], [], []
        for split in ("train", "test"):
            raw = _idx(gz / f"emnist-byclass-{split}-images-idx3-ubyte.gz")
            folded = np.array([mapping[int(v)] for v in _idx(gz / f"emnist-byclass-{split}-labels-idx1-ubyte.gz")])
            keep = _select(folded, per_class)
            # EMNIST images are stored transposed.
            placed, inked = geometry.place(raw[keep].transpose(0, 2, 1))
            images.append(placed)
            chars.append(folded[keep][inked])
            writers.append(np.full(int(inked.sum()), f"emnist-{split}"))
        np.savez(cache, images=np.concatenate(images), chars=np.concatenate(chars), writers=np.concatenate(writers))
    with np.load(cache, allow_pickle=False) as data:
        images, chars, writers = data["images"], data["chars"], data["writers"]
    return [Sample(str(c), str(w), (), "emnist", str(c), img) for img, c, w in zip(images, chars, writers, strict=True)]
