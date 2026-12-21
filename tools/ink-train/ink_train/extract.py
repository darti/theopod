"""Appends a collection session's characters to the finger samples (t-436).

usage: python -m ink_train.extract [SESSION_LOG [DATA_LOG]]

Without SESSION_LOG, takes the newest session `just ink-collect` (or `ink-confusions`) wrote in
`sessions/` (git-ignored: a serial log holds more than ink).

Keeps only the `ink` records of the serial log, drops each character the
writer redid (`ink undo w=N` follows it), and refuses a writer number the
data already holds: one number is one person. A `just ink-confusions`
session (t-457) adds to its own known writer, but never to a gate writer.
"""

import re
import sys
import tempfile
from collections import Counter
from pathlib import Path

from ink_train import finger

DATA = Path(__file__).resolve().parents[1] / "data" / "finger.log"
SESSIONS = Path(__file__).resolve().parents[1] / "sessions"
"""Where `just ink-collect` writes one log per session, named by start time."""
_UNDO = re.compile(r"(?:\[ink\]| -) ink undo w=(\d{1,3})$")
_CONFUSIONS = re.compile(r"(?:\[ink\]| -) ink confusions w=(\d{1,3})$")


class ExtractError(Exception):
    """The session cannot be added to the data."""


def records(text: str) -> list[tuple[int, list[str]]]:
    """Returns each character's record lines, redone characters left out."""
    done: list[tuple[int, list[str]]] = []
    pending: list[str] = []
    for line in text.splitlines():
        if (undo := _UNDO.search(line)) is not None:
            writer = int(undo.group(1))
            for i in range(len(done) - 1, -1, -1):
                if done[i][0] == writer:
                    del done[i]
                    break
            continue
        match = finger._LINE.search(line)
        if match is None:
            continue
        pending.append("INFO - " + line[line.index("ink w=") :])
        part, parts = match.group(3), match.group(4)
        if part == parts:
            done.append((int(match.group(1)), pending))
            pending = []
    if pending:
        done.append((-1, pending))
    return done


def append(session: Path, data: Path = DATA) -> dict[int, int]:
    """Appends `session` to `data`; returns the characters added per writer."""
    session, data = Path(session), Path(data)
    if session.stat().st_size > finger.MAX_LOG:
        raise ExtractError(f"log over {finger.MAX_LOG // (1024 * 1024)} MB: {session}")
    text = session.read_text(encoding="utf-8", errors="replace")
    found = records(text)
    lines = [line for _, record in found for line in record]
    if not lines:
        raise ExtractError(f"no ink record in {session}")
    with tempfile.TemporaryDirectory() as tmp:
        check = Path(tmp) / "session.log"
        check.write_text("".join(line + "\n" for line in lines))
        finger.load(check)
    counts = Counter(writer for writer, _ in found)
    # Writers a confusions session asks again: known, so not a clash.
    again = {int(m.group(1)) for line in text.splitlines() if (m := _CONFUSIONS.search(line))}
    gate = {int(w.removeprefix("finger_w")) for w in finger.GATE_WRITERS}
    if clash := sorted(again & gate & counts.keys()):
        raise ExtractError(f"writer {', '.join(map(str, clash))} is a gate writer: never trained on")
    if data.exists():
        known = {int(s.writer.removeprefix("finger_w")) for s in finger.load(data)} - again
        if clash := sorted(known & counts.keys()):
            raise ExtractError(
                f"writer {', '.join(map(str, clash))} already in {data}: pick a new number"
            )
        # A confusions session lifts the clash above, not this one: the same
        # samples twice would weigh them double in training.
        present = set(data.read_text(encoding="utf-8").splitlines())
        if any(line in present for line in lines):
            raise ExtractError(f"{session} already extracted into {data}")
    with data.open("a", encoding="utf-8") as out:
        out.writelines(line + "\n" for line in lines)
    return dict(counts)


def latest_session(sessions: Path) -> Path:
    """Returns the newest session log: names sort by start time."""
    logs = sorted(sessions.glob("*.log")) if sessions.is_dir() else []
    if not logs:
        raise ExtractError(f"no session log in {sessions}: run just ink-collect first")
    return logs[-1]


def main(argv: list[str]) -> int:
    if len(argv) > 2:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        session = Path(argv[0]) if argv else latest_session(SESSIONS)
        added = append(session, Path(argv[1]) if len(argv) > 1 else DATA)
    except (ExtractError, finger.FingerError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    for writer, count in sorted(added.items()):
        print(f"writer {writer}: {count} characters added")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
