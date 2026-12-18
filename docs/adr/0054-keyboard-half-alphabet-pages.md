# ADR-0054: Keyboard with half-alphabet pages

- Status: Accepted; grid and pages superseded by ADR-0056 (t-390)
- Date: 2026-12-17
- Related: t-380 (t-385, t-386); supersedes the grid and pages of ADR-0049;
  ADR-0039 (accessibility stripped), ADR-0051 (Wi-Fi screen)
- Spec: `docs/superpowers/specs/2026-12-17-keyboard-halves-design.md`

## Context

On the board, the ADR-0049 keyboard (6 columns in portrait, 8 in landscape)
gave keys of about 55×53 px, under the 64 px rule of `docs/design/README.md`.
The bottom row was very hard to hit: touches near the bottom edge land below
what is drawn (t-288, t-329), and the keyboard had no `reach`. The users are
an 11-year-old child and a parent typing a Wi-Fi password.

## Decision

- **One 5 × 4 grid in both orientations.** Keys up to 64 px high (about
  67×64 in portrait, 83×57 in landscape). `wide` only keeps the field at
  48 px in landscape.
- **Letters in two halves.** a–m and n–z, 13 letters each, then ⇧, a half
  key naming the other half (`n–z` / `a–m`), `123`, a 3-cell space bar and
  OK. ⇧ keeps its rules (once, twice locks, lagon outline) and survives a
  change of half; going to the symbols lifts an unlocked ⇧.
- **Symbols on three sheets.** `1234567890.,-_@!?` and
  ``'#&*+/:;=$%()~^\|`` (17 each), then ``[]{}<>"` `` and é è ê à ç ù ô î
  (16, plus a space), cycled by one
  key naming the next sheet (`2/3`, `3/3`, `1/3`), then `abc` (back to the
  last letter half) and OK. Every printable ASCII character keeps a key.
- **Touch areas.** Each key's area covers half the gaps around it
  (`pad`, s1/2). The bottom row's area reaches the bottom of the screen:
  the slack under the grid plus `reach`, a new `Keyboard` input set by the
  owner to its margin below the keyboard (`list-margin` on the Wi-Fi screen
  and in the gallery).
- **Wi-Fi in landscape.** « Mot de passe incorrect » is not drawn as a line
  above the keyboard (it would leave 41 px keys) but over the header's
  title, in corail. The network's row is hidden while the keyboard is up.
  The message lies outside the screen's layout and the title keeps its
  binding: a layout that depends on `wide` is a Slint binding loop in the
  gallery.
- The field row, BOOT = OK, PWR = Retour, `ready`, `typed` / `erased`,
  `reset()` and the owner-keeps-the-text rules of ADR-0049 stay.

## Consequences

- One more tap to reach the other half of the alphabet; alphabetical order
  keeps each letter easy to find.
- Every owner that leaves a margin under the keyboard sets `reach` to it,
  or the strip below the bottom row stays dead.
- Tests cannot read key labels (ADR-0039): they track the sheet themselves
  and check geometry and typed text.
