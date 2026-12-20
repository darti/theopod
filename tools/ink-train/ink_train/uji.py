"""UJI Pen Characters v2 loader (on-line strokes, 60 writers)."""

import re
from pathlib import Path

import numpy as np

from . import classes, geometry
from .sample import Sample

BASELINE = 0.75
"""Box height of the writing baseline (`position.rs`)."""
CAP = 0.5
"""Box height of a capital letter."""
_X_LETTERS = set("acemnorsuvwxz")
_WRITER = re.compile(r"^(?:trn|tst)_([A-Z]+_W\d+)-\d+$")
_LABELS: dict[str, str] = {
    **{c: c for c in classes.CLASSES if len(c) == 1},
    **{m: name for name, members in classes.MEMBERS.items() for m in members},
}


def label_of(char: str) -> str | None:
    """Returns the class of a UJI character, `None` for dropped ones."""
    if not char.isascii():
        return None
    return _LABELS.get(char.lower())


def parse(text: str) -> list[Sample]:
    """Parses `WORD` blocks; drops non-ASCII characters and folds case.

    Each writer's characters are scaled and shifted together so their
    baseline sits at `BASELINE`, keeping the position the rules read.
    """
    raw = []
    lines = iter(text.splitlines())
    for line in lines:
        line = line.strip()
        if not line.startswith("WORD "):
            continue
        _, char, token = line.split(maxsplit=2)
        writer = _WRITER.match(token)
        if writer is None:
            raise ValueError(f"unexpected writer token {token!r}")
        count = next(lines).split()
        if count[0] != "NUMSTROKES":
            raise ValueError(f"expected NUMSTROKES after {line!r}")
        strokes = []
        for _ in range(int(count[1])):
            head, _, coords = next(lines).partition("#")
            n = int(head.split()[1])
            xy = np.array(coords.split(), dtype=np.float32).reshape(-1, 2)
            if len(xy) != n:
                raise ValueError(f"{token}: {len(xy)} points, header says {n}")
            strokes.append(xy)
        label = label_of(char)
        if label is not None:
            raw.append((label, writer.group(1), char, strokes))
    frames = {w: _frame([(c, s) for _, ww, c, s in raw if ww == w]) for w in {r[1] for r in raw}}
    samples = []
    for label, w, char, strokes in raw:
        baseline, scale = frames[w]
        lo, hi = geometry.bounds(strokes)
        mid_x = (lo[0] + hi[0]) / 2
        placed = [
            np.stack([(s[:, 0] - mid_x) * scale + 0.5, (s[:, 1] - baseline) * scale + BASELINE], axis=1)
            for s in strokes
        ]
        samples.append(Sample(label, w, geometry.into_box(placed), "uji", char.lower()))
    return samples


def _frame(chars: list[tuple[str, list[np.ndarray]]]) -> tuple[float, float]:
    """Returns a writer's baseline (raw units) and raw-to-box scale.

    The baseline is the median bottom of x-height letters; the scale maps
    the median capital height to `CAP`. Missing letters fall back to all
    the writer's characters.
    """
    boxes = [(c, *geometry.bounds(s)) for c, s in chars]
    bottoms = [hi[1] for c, lo, hi in boxes if c in _X_LETTERS] or [hi[1] for _, lo, hi in boxes]
    caps = [hi[1] - lo[1] for c, lo, hi in boxes if c.isupper() and c not in "JQ"]
    caps = caps or [float((hi - lo).max()) for _, lo, hi in boxes]
    height = float(np.median(caps))
    return float(np.median(bottoms)), CAP / height if height > 0 else 1.0


def load(path: Path) -> list[Sample]:
    """Loads `ujipenchars2.txt` (or the directory holding it)."""
    path = Path(path)
    if path.is_dir():
        path = path / "ujipenchars2.txt"
    return parse(path.read_text(encoding="utf-8"))
