"""Class list and input modes shared with `crates/theo-ink/src/classes.rs`.

This module is the single source of truth: the exported sidecar carries
these lists and the Rust tests check them against it.
"""

LETTERS = [chr(c) for c in range(ord("a"), ord("z") + 1)]
DIGITS = [str(d) for d in range(10)]
SYMBOLS = list("@#&+=*;:!?\"()[]{}<>/$%^~|\\")
MERGED = ["dot", "tick", "dash"]

CLASSES: list[str] = LETTERS + DIGITS + SYMBOLS + MERGED
"""The 65 model outputs, in output order."""

MEMBERS: dict[str, list[str]] = {
    "dot": ["."],
    "tick": ["'", "`", ","],
    "dash": ["-", "_"],
}
"""Characters a merged class can stand for (others stand for themselves)."""


def _indices(names: list[str]) -> list[int]:
    return [CLASSES.index(n) for n in names]


MODES: dict[str, list[int]] = {
    "abc": _indices(LETTERS),
    "123": _indices(DIGITS),
    "sym": _indices(SYMBOLS + MERGED),
}
"""Class indices each input mode allows."""

EMITTED: dict[str, list[str]] = {
    mode: [m for i in idx for m in MEMBERS.get(CLASSES[i], [CLASSES[i]])]
    for mode, idx in MODES.items()
}
"""The 68 characters each mode can type."""

assert len(CLASSES) == 65
assert len(SYMBOLS) == 26
