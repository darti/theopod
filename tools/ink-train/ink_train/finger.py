"""Reads the finger test set from the board's `/theo.log` or serial log.

`crates/theo-ink/src/record.rs` writes each character as `ink` lines;
the SD logger prefixes them with `<LEVEL> [ink] `, the serial monitor with
`<LEVEL> - `. The log comes off the board, so every bound is checked before
anything is kept.
"""

import re
from pathlib import Path

import numpy as np

from .classes import CLASSES, MEMBERS
from .sample import Sample

MAX_LOG = 64 * 1024 * 1024
"""Largest log accepted, in bytes."""
MAX_RECORD = 64 * 1024
"""Largest record (one line, or all parts joined), in bytes."""
MAX_PARTS = 64
SCALE = 1000

GATE_WRITERS = ("finger_w3",)
"""Finger writers kept for the gate (t-410): never trained on."""
_LINE = re.compile(r"(?:\[ink\]| -) ink w=(\d{1,3}) c=((?:[0-9a-f]{2}){1,8}) p=(\d+)/(\d+) s=(\S*)$")
_LABELS = {m: label for label, members in MEMBERS.items() for m in members}


class FingerError(ValueError):
    """The log holds a malformed or oversized record."""


def label_of(char: str) -> str:
    """Returns the model class a typed character belongs to."""
    label = _LABELS.get(char, char)
    if label not in CLASSES:
        raise FingerError(f"unknown target {char!r}")
    return label


def load(log_path: Path) -> list[Sample]:
    """Returns every recorded character, parts joined; other lines are ignored.

    Records listed in `<log>.excluded` (`w=N c=HEX n=K  reason`: the K-th
    record of that writer and character) are left out.
    """
    log_path = Path(log_path)
    excluded = _excluded(log_path.with_suffix(".excluded"))
    seen: dict[tuple[int, str], int] = {}
    if log_path.stat().st_size > MAX_LOG:
        raise FingerError(f"log over {MAX_LOG // (1024 * 1024)} MB: {log_path}")
    samples = []
    pending: tuple[str, str, int, list[str]] | None = None
    text = log_path.read_text(encoding="utf-8", errors="replace")
    for number, line in enumerate(text.splitlines(), 1):
        if " ink w=" not in line:
            continue
        if len(line) > MAX_RECORD:
            raise FingerError(f"line {number}: record over 64 KB")
        match = _LINE.search(line)
        if match is None:
            continue
        writer, target, part, parts, body = match.groups()
        part, parts = int(part), int(parts)
        if not 1 <= parts <= MAX_PARTS or not 1 <= part <= parts:
            raise FingerError(f"line {number}: part {part}/{parts} outside 1..64")
        key = (writer, target, parts)
        if part == 1:
            if pending is not None:
                raise FingerError(f"line {number}: part {len(pending[3]) + 1} missing before it")
            pending = (*key, [])
        elif pending is None or pending[:3] != key or len(pending[3]) + 1 != part:
            raise FingerError(f"line {number}: unexpected part {part}/{parts}")
        pending[3].append(body)
        if sum(map(len, pending[3])) > MAX_RECORD:
            raise FingerError(f"line {number}: record over 64 KB")
        if part == parts:
            ident = (int(writer), target)
            seen[ident] = seen.get(ident, 0) + 1
            if (*ident, seen[ident]) in excluded:
                excluded.discard((*ident, seen[ident]))
            else:
                samples.append(_sample(*pending[:2], "".join(pending[3]), number))
            pending = None
    if pending is not None:
        raise FingerError(f"log ends before part {len(pending[3]) + 1}/{pending[2]}")
    if excluded:
        stale = ", ".join(f"w={w} c={c} n={n}" for w, c, n in sorted(excluded))
        raise FingerError(f"excluded records not in the log: {stale}")
    return samples


_EXCLUDED = re.compile(r"w=(\d{1,3}) c=((?:[0-9a-f]{2}){1,8}) n=(\d{1,4})(?:\s.*)?$")


def _excluded(path: Path) -> set[tuple[int, str, int]]:
    """Returns the (writer, hex character, occurrence) records to leave out."""
    if not path.exists():
        return set()
    wanted = set()
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        match = _EXCLUDED.fullmatch(line)
        if match is None:
            raise FingerError(f"excluded line {number}: expected w=N c=HEX n=K")
        wanted.add((int(match[1]), match[2], int(match[3])))
    return wanted


def _sample(writer: str, target: str, body: str, number: int) -> Sample:
    try:
        char = bytes.fromhex(target).decode("ascii")
        strokes = []
        for stroke in body.split("|"):
            points = np.array(
                [[int(v) for v in token.split(",")] for token in stroke.split(";") if token],
                dtype=np.int64,
            )
            if points.ndim != 2 or points.shape[1] != 3:
                raise ValueError("point without x,y,t")
            strokes.append(points)
    except ValueError as e:
        raise FingerError(f"line {number}: {e}") from e
    for points in strokes:
        if (points[:, :2] < 0).any() or (points[:, :2] > SCALE).any():
            raise FingerError(f"line {number}: coordinate outside 0..1000")
    return Sample(
        label_of(char),
        f"finger_w{int(writer)}",
        tuple((p[:, :2] / SCALE).astype(np.float32) for p in strokes),
        "finger",
        char,
    )
