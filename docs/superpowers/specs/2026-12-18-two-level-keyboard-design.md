# Two-level keyboard with a Slint text field (t-390)

## Intent and why

Field report on the board after t-380: the keys are still far too small,
the space bar catches taps meant for the row below, and the cursor cannot
be moved inside the password. The user asked for the two-level approach
(pick a group, then the character) and for one reusable component, for
the Wi-Fi password now and the show search (t-343) later. It replaces the
5 × 4 half-alphabet keyboard (ADR-0054).

The screen is 368×448 (portrait) or 448×368 (landscape), about 0.105 mm/px.
The user's brief assumed 400×300; the grid below is scaled to the real
screen, every key at least the brief's 122×55 px.

## Goals, non-goals, anti-goals

- Goals: keys of at least 122×55 px; every tap inside the keyboard does
  something; a movable cursor; a 20-character password mixing capitals,
  digits and symbols types without error; one component for passwords and
  search.
- Non-goals: dictionary, prediction, accented letters (WPA refuses them;
  search goes without, decided with the user), the search screen itself
  (t-343).
- Anti-goals: overlapping touch areas; a dead zone between keys; a typed
  password left on screen after leaving.

## Approaches

- **Slint `TextInput` fed by key events (picked).** The field is a
  `TextInput` (password mode, or plain text for search). A key does not
  edit the text: the firmware (and theo-sim) dispatches a
  `WindowEvent::KeyPressed`/`KeyReleased` with the character, or
  `Key::Backspace`, to the window, so the focused `TextInput` inserts or
  erases at its cursor. A tap in the field moves the cursor (Slint's own
  behaviour). Slint has no substring, so this is the only way to edit at
  the cursor.
- Keep the owner-edited text (`typed`/`erased`, `theo_text`) and draw a
  fake cursor: no real cursor movement without reimplementing text
  hit-testing. Rejected.

## Layout (decided with the user)

- The 56 px header stays (back, network name; in landscape « Mot de passe
  incorrect » over the title as now).
- Field: 44 px high, full width minus margins, under the header.
  Right: an eye button (48×44 touch) toggling masked / shown (password
  mode only). Small grey line inside the field, right-aligned: character
  count and current layer (`12 · abc`), and for 1 s after each typed
  character that character (`12 · abc · k`), since Slint's password mode
  cannot show the last character in place.
- Keyboard: 3 columns × 4 rows filling the rest, gaps `Theme.s1`.
  Portrait keys ≈ 114×78 px, landscape ≈ 142×59 px. Each key's touch area
  extends halfway to its neighbours; the bottom row's down to the screen
  edge, the outer columns to the screen sides. No two touch areas overlap
  (tested).
- Size criterion (my call): the brief's 122 px width cannot fit three
  columns in 368 px (3 × 122 + gaps > 368). The criterion is keys at least
  55 px high and at least 110 px wide; portrait keys (≈114×78) have more
  area than 122×55.

## Level 1: groups (rows 1–3), functions (row 4)

1. `abcdefghi`  2. `jklmnopqr`  3. `stuvwxyz`
4. `0123456789` 5. `@#&_-+=*`   6. `.,;:!?'`
7. `()[]{}<>/`  8. ``$%^~|`"\`` 9. espace (types a space, no level 2)

Row 4: `⇧`, `⌫`, `✓`. Group 8 gains `"` and `\` (missing from the brief;
WPA allows them), so the groups cover all printable ASCII. Group keys show
their characters in small type (uppercase letters while ⇧ is on).

## Level 2: characters

The group's characters on the same grid, one per key, big type, reading
order. A tap types it and returns to level 1. Row 4: `←` (back to groups),
`⌫`, `✓`. Group 4 (10 characters): `1`–`9` in the 3 × 3, `0` takes the `⌫`
cell of row 4, so that page has no ⌫ (my call: back on level 1 right after
the digit). Groups with fewer than 9 characters leave cells empty: an
empty cell acts as `←`, so no tap is lost.

## Behaviour

- `⇧`: capital for the next letter; double tap (within 400 ms) locks;
  a tap on a locked ⇧ lifts it. On: écume fill; locked: lagon outline.
  ⇧ only affects letters and survives level 2 → 1 until a letter is typed.
- Keys act on release; the pressed key turns écume at once. A press
  starting less than 25 ms after the previous release is ignored
  (debounce).
- `⌫` tap: erase before the cursor. Hold ≥ 500 ms: clear the field
  (no repeat; replaces t-380's repeating ⌫); the release after a clear
  erases nothing.
- Debounce applies to any key: a press within 25 ms of the last release
  is dropped (a deliberate double tap is far slower).
- `✓` (and BOOT) stays dimmed until the owner says the text is `ready`
  (Wi-Fi: valid WPA password, unchanged rule).
- Maximum length enforced by the owner (Wi-Fi: 64), by trimming in the
  field's `edited`.
- Clearing: the field is emptied on ✓, on leaving (PWR, header, screen
  change) and after 60 s without a touch on the keyboard or the field
  (a `Timer` in the component; the idle clear also returns to level 1 and
  lifts ⇧, and leaves the owner's other state alone). Slint's string
  copies cannot be zeroed; the brief's « effacé de la mémoire » is met as
  far as the firmware's own buffers go (`theo-wifi` already zeroes its
  `Passphrase`). Said in the ADR.

## Component and contract

- `ui/components/keyboard.slint` becomes the two-level keyboard with its
  field: `in property <bool> secret` (password mode + eye), `in property
  <bool> ready`, `in property <length> reach`, `in-out property <string>
  text`, `callback accepted()`. It emits `key(string)` / `erase()` /
  `clear()`; the bridge turns them into window key events.
- `ui/pod.slint` gains the global callback the bridge implements
  (`keyboard-key(string)`, `keyboard-erase()`), documented there. The
  firmware queues the event and dispatches it after the current event
  handler returns (no re-entrant `dispatch_event`); theo-sim does the same.
- `wifi.slint` uses it as before; the refused-password rules (t-342, t-380)
  are unchanged.
- theo-sim gallery page 6 shows the new keyboard (portrait and landscape).

## Focus, hardware buttons, event timing (my calls)

- The field takes focus when the keyboard opens (`focus()` in `init`) and
  keys never take it (`PressArea` is not focusable), so it keeps it.
- BOOT is dispatched as Return today: the single-line `TextInput` consumes
  it and fires `accepted`, wired to the keyboard's ✓ (gated on `ready`),
  so BOOT still means OK. PWR (Escape) is not handled by `TextInput` and
  bubbles to the root `FocusScope` as now. Both pinned by tests.
- The key's character comes from the keyboard (already capitalised by ⇧)
  in `key(string)`; the bridge sends it unchanged. The keyboard updates
  its own state (level, ⇧, last character shown) when it emits the key.
- Queued key events are drained in the same UI-loop pass, before the frame
  is rendered, so the screen never shows a stale text.
- The empty field shows a separate placeholder `Text`.

## Tests and old contract

- Keyboard UI tests are rewritten against the new component and real key
  events. `TextEdit.append`/`erase` go if nothing else uses them.
- Wi-Fi length: trim to 64 characters in `edited`; the keyboard only types
  ASCII, so characters are bytes and `passphrase-valid` keeps its rule.
- `ready` defaults to `true` (search).

## Docs

New ADR (next free number), superseding ADR-0054's grid and ADR-0049's
`typed`/`erased` contract; `docs/design/README.md` section 6 and the Wi-Fi
paragraph rewritten.

## Left to the builder

Exact type sizes and spacing within keys; test names; how the queued key
events reach the UI loop, within the no-unbounded-wait rule (ADR-0009).
