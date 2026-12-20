"""Samples per class and source, and the minimum the training needs."""

from collections import Counter

from .classes import CLASSES
from .sample import Sample


class CoverageError(Exception):
    """A class has fewer samples than the minimum."""


def report(samples: list[Sample]) -> dict[str, dict[str, int]]:
    """Counts samples per class, then per source, for every class."""
    counts = Counter((s.label, s.source) for s in samples)
    out: dict[str, dict[str, int]] = {c: {} for c in CLASSES}
    for (label, source), n in sorted(counts.items()):
        out[label][source] = n
    return out


def check(report: dict[str, dict[str, int]], minimum: int = 200) -> None:
    """Raises `CoverageError` naming every class below `minimum` samples."""
    short = {c: sum(sources.values()) for c, sources in report.items() if sum(sources.values()) < minimum}
    if short:
        raise CoverageError(f"classes under {minimum} samples: {short}")


def table(report: dict[str, dict[str, int]]) -> str:
    """Formats the report as a Markdown table."""
    sources = sorted({s for row in report.values() for s in row})
    lines = ["| class | " + " | ".join(sources) + " | total |", "|---" * (len(sources) + 2) + "|"]
    for c, row in report.items():
        name = c.replace("|", "\\|")
        cells = [str(row.get(s, 0)) for s in sources]
        lines.append(f"| `{name}` | " + " | ".join(cells) + f" | {sum(row.values())} |")
    return "\n".join(lines)
