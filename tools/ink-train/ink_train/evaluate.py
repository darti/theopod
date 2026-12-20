"""Gate metrics on emitted characters, scored through `ink-raster eval`.

`python -I -m ink_train.evaluate --finger <log> --writers 1,2,3` replays
the finger records of those writers through the committed model (the
same Rust code as the board), prints PASS, FAIL or INCONCLUSIVE and
stores the report as `metrics.finger` in `ink.json`. `--held-out` does
the same for the UJI writers training never saw (`metrics.held_out`).
"""

import argparse
import json
import subprocess
from collections.abc import Iterable, Sequence
from pathlib import Path

from . import finger
from .classes import EMITTED
from .sample import Sample

TOP1 = 0.93
TOP3 = 0.98
CLASS_TOP1 = 0.80
MIN_CLASS = 10
"""Samples a character needs before its accuracy counts."""

ROOT = Path(__file__).resolve().parents[3]
INK_RASTER = ROOT / "target/aarch64-apple-darwin/release/ink-raster"
SIDECAR = ROOT / "crates/theo-ink/model/ink.json"


def report(
    results: Iterable[tuple[str, Sequence[str]]], expected: Iterable[str] = ()
) -> dict:
    """Scores `(written char, [best three])` pairs against the gate.

    Every character in `expected` is reported, inconclusive when missing.
    """
    per: dict[str, list[int]] = {c: [0, 0] for c in expected}
    hits1 = hits3 = count = 0
    for char, best in results:
        count += 1
        top1 = bool(best) and best[0] == char
        hits1 += top1
        hits3 += char in best[:3]
        per.setdefault(char, [0, 0])
        per[char][0] += 1
        per[char][1] += top1
    classes = {
        c: {"count": n, "top1": h / n if n else 0.0, "inconclusive": n < MIN_CLASS}
        for c, (n, h) in per.items()
    }
    top1 = hits1 / count if count else 0.0
    top3 = hits3 / count if count else 0.0
    weak = [c for c, r in classes.items() if not r["inconclusive"] and r["top1"] < CLASS_TOP1]
    if count and (top1 < TOP1 or top3 < TOP3 or weak):
        verdict = "FAIL"
    elif not count or any(r["inconclusive"] for r in classes.values()):
        verdict = "INCONCLUSIVE"
    else:
        verdict = "PASS"
    return {"count": count, "top1": top1, "top3": top3, "classes": classes, "verdict": verdict}


def mode_of(char: str) -> str:
    """Returns the input mode that types `char`."""
    return next(m for m, chars in EMITTED.items() if char in chars)


def candidates(samples: Sequence[Sample], binary: Path = INK_RASTER) -> list[list[str]]:
    """Returns the three candidates the board would show for each sample."""
    lines = "".join(
        json.dumps(
            {"strokes": [p.tolist() for p in s.strokes], "mode": mode_of(s.char)}
        )
        + "\n"
        for s in samples
    )
    out = subprocess.run(
        [str(binary), "eval"], input=lines, capture_output=True, text=True, check=True
    ).stdout
    return [json.loads(line)["best"] for line in out.splitlines()]


def evaluate(samples: Sequence[Sample], binary: Path = INK_RASTER) -> dict:
    """Runs `samples` through the board's code and scores them."""
    best = candidates(samples, binary)
    expected = sorted({c for chars in EMITTED.values() for c in chars})
    return report(((s.char, b) for s, b in zip(samples, best, strict=True)), expected)


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    which = parser.add_mutually_exclusive_group(required=True)
    which.add_argument("--finger", type=Path, help="serial log from just ink-collect (or /theo.log)")
    which.add_argument("--held-out", action="store_true", help="the held-out UJI writers")
    parser.add_argument("--writers", help="comma-separated finger writer numbers")
    parser.add_argument("--sidecar", type=Path, default=SIDECAR)
    args = parser.parse_args(argv)
    if args.held_out:
        from . import datasets, train, uji

        samples = train.split(uji.load(datasets.fetch("uji")))[1]
        writers, key = set(train.HELD_OUT), "held_out"
    else:
        if not args.writers:
            parser.error("--finger needs --writers")
        writers = {f"finger_w{int(w)}" for w in args.writers.split(",")}
        metrics = json.loads(args.sidecar.read_text()).get("metrics", {})
        if trained := writers & set(metrics.get("finger_writers_trained", [])):
            raise SystemExit(f"the model was trained on {', '.join(sorted(trained))}")
        samples = [s for s in finger.load(args.finger) if s.writer in writers]
        key = "finger"
    result = evaluate(samples)
    result["writers"] = sorted(writers)
    sidecar = json.loads(args.sidecar.read_text())
    sidecar.setdefault("metrics", {})[key] = result
    args.sidecar.write_text(json.dumps(sidecar, indent=2) + "\n")
    weak = sorted(c for c, r in result["classes"].items() if r["inconclusive"] or r["top1"] < CLASS_TOP1)
    print(f"{result['verdict']}: {result['count']} characters, top-1 {result['top1']:.3f}, top-3 {result['top3']:.3f}")
    if weak:
        print("below 80 % or under 10 samples: " + " ".join(weak))
    return 0 if result["verdict"] == "PASS" else 1


if __name__ == "__main__":
    raise SystemExit(main())
