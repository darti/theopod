# ADR-0056: Two-level keyboard on a Slint text field

- Status: Accepted; board check pending
- Date: 2026-12-18
- Related: t-390; supersedes the grid of ADR-0054 and the typed / erased
  contract of ADR-0049; ADR-0009 (bounded waits), ADR-0008 (BOOT),
  ADR-0051 (Wi-Fi screen)
- Spec: `docs/superpowers/specs/2026-12-18-two-level-keyboard-design.md`

## Context

The 5 × 4 keyboard of ADR-0054 still had keys of 67×64 px, and the field
was a read-only label: the cursor could not move, so a typo in a 20
character password meant erasing everything after it. Field reports also
showed the space bar catching taps meant for the row below.

## Decision

- **Two levels on a 3 × 4 grid.** Level 1 shows nine groups (`abcdefghi`,
  `jklmnopqr`, `stuvwxyz`, `0123456789`, `@#&_-+=*`, `.,;:!?'`,
  `()[]{}<>/`, ``$%^~|`"\``, and the space bar), then ⇧, ⌫ and ✓. A tap on a
  group shows its characters on level 2, one per key, then ← ⌫ ✓; a tap on a
  character types it and returns to level 1. An empty cell of level 2 goes
  back. Keys are at least 110 px wide and 55 px high in portrait (about
  114×78); in landscape the status bar and header leave 49 px.
- **The field is a Slint `TextInput`.** The keyboard emits `key(string)` and
  `erase()`; the owner relays them to `Pod.keyboard-key` and
  `Pod.keyboard-erase`; a bridge (firmware `src/keyboard_ui.rs`, simulator
  `bind_keyboard.rs`) turns them into window key events (the character, or
  Backspace), so the field edits at its cursor and a tap in the field moves
  it. `TextEdit.append` and `TextEdit.erase` are removed; `passphrase-valid`
  stays. `text` is two-way bound, and the owner's maximum is the
  `max-length` input: the keyboard stops emitting at the limit, since Slint
  cannot truncate a string.
- **No re-entrant dispatch.** The bridge queues the edit; the firmware UI
  loop drains the queue once per pass, after `update_timers_and_animations`
  and before rendering (the simulator uses a zero-delay timer). A key event
  is never dispatched from inside a Slint callback.
- **Touch areas partition the keyboard.** Each key's area reaches halfway to
  its neighbours, the outer columns reach the screen sides and the bottom
  row reaches `reach`: no overlap, no dead zone (tested over every point).
- **Behaviour.** Keys act on release; a press within 25 ms of a release is
  ignored. ⇧ once capitalises one letter, twice within 400 ms locks, a tap
  lifts. A 500 ms hold on ⌫ clears the field, and its release erases
  nothing. The keyboard clears its field after 60 s without a touch. The
  eye shows or hides a password (hidden behind dots by default; the fonts
  map U+25CF, Slint's fixed password character, to their bullet); a small line shows the length
  and layer, and the last character for a second (Slint's password mode
  cannot show it in place). ✓ stays dimmed until `ready`.
- **BOOT and PWR.** The field holds the focus, so BOOT (Return) is taken by
  the `TextInput` as `accepted` on press (ADR-0008's release rule does not
  apply there), `ready` gating it. PWR (Escape) is turned into `cancelled`
  by a `FocusScope` around the field, on release after its own press,
  because the screen's own scope is a sibling, not an ancestor. When the
  keyboard closes, `main.slint` takes the focus back.

## Consequences

- Slint copies of the typed string cannot be zeroed: a password may remain
  in freed memory until overwritten. The old keyboard had the same property
  through `TextEdit.append`.
- The password-mode dot (U+25CF) is not in the embedded fonts: hidden
  characters may draw as nothing on the board. The eye defaults to shown.
- A long BOOT can submit the field and then sleep, and a BOOT on a dark
  screen reaches the field; both are board checks.
- `theo-text`'s `fitting_key` and `erased` are no longer used by the
  firmware.
