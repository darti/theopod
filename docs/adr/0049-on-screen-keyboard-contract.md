# ADR-0049: On-screen keyboard contract

- Status: Accepted; used by the firmware Wi-Fi screen (t-342, ADR-0051);
  grid and pages superseded by ADR-0054 (t-380); typed / erased
  contract superseded by ADR-0056 (t-390)
- Date: 2026-12-14
- Related: t-341, t-342 (Wi-Fi), t-343 (search), ADR-0034 (UI contract and
  simulator), ADR-0037 (design system), ADR-0039 (accessibility stripped)

## Context

The Wi-Fi password (t-342) and the show search (t-343) need text entry on a
368x448 touch screen, for an 11-year-old. Slint 1.18 has no substring
function, so a component cannot erase the last character of its own text
property, and the software renderer embeds only the glyphs of `.slint`
literals and `Charset`.

## Decision

- **Owner keeps the text.** `Keyboard` (`ui/components/keyboard.slint`)
  takes `in property <string> text` and reports `typed(string)` (one
  character, or a space), `erased()`, `accepted()` and `cancelled()`. The
  screen that owns the text applies the edits and feeds the text back.
- **Edits in `theo-text`.** A `no_std`, allocation-free crate counts in
  `char`s: `accepts(text, key, max_chars, max_bytes)` (length limit, empty key
  refused, and the owner's UTF-8 capacity: a `heapless::String<N>` holds
  `N` bytes, an SSID 32, an accent takes 2),
  `erase_point(text)` (byte index that drops the last `char`, so `é` erases
  whole) and `max_chars(i32)` (a Slint `int` to a count, negative as zero).
  The simulator and the firmware (`src/wifi_ui.rs`) use it: one rule set.
- **No `max-length` in the keyboard.** The owner checks `accepts` before
  appending; a second limit in Slint could disagree with it.
- **Pages** (superseded by ADR-0054: 5 × 4 grid, letters in two halves,
  three symbol sheets). Alphabetical letters (lower, upper via ⇧: once, then locked,
  then lifted), `123` (digits and punctuation), `#+=` (the other ASCII
  symbols and the French lowercase accents): every printable ASCII
  character has a key, as a WPA password may use any. No uppercase accents. 6 columns in portrait, 8
  in landscape; the space bar fills the last row; the key height fits the
  tallest page of the orientation (at most 64 px, at least 48 px in the
  gallery's budget).
- **Masking.** With `secret`, the text shows by default (a child typing
  alone must see the mistakes); the eye hides it until `reset()`. Hidden,
  the field draws one dot per character (Slint's `character-count`, grapheme clusters: the
  keys only type single-`char` ones; a pre-filled text in t-342 must be
  NFC) and the text is in no `Text` element.
- **Buttons.** BOOT is OK (`boot()`), PWR is Retour (`pwr()`).
- **In the firmware since t-342.** `ui/main.slint` opens the keyboard from
  Paramètres › Wi-Fi (`ui/screens/wifi.slint`); the theo-sim gallery
  (pages 4 and 6) still demonstrates it (ADR-0034: no simulator code in
  `ui/main.slint`).
- Amendment (t-342, 2026-12-16): **`TextEdit` global.** Slint cannot call
  Rust from a component, so `ui/pod.slint` exports a pure `TextEdit` global
  the backend binds to `theo-text` and `theo-wifi` (the simulator in
  `bind_keyboard`, the firmware in `src/wifi_ui.rs`): `append(text, key,
  max-chars, max-bytes)` returns `text` + `key`, or `text` unchanged past
  either limit (`accepts`); `erase(text)` drops the last `char`
  (`erase_point`); `passphrase-valid(text)` says whether `text` is a WPA
  password (8..=63 printable ASCII characters or 64 hex digits). No state,
  nothing logged. An owner routes `typed`/`erased` through it.
- Amendment (t-342, 2026-12-16): **`ready`.** `Keyboard` takes
  `in property <bool> ready` (default true): while false, OK is dimmed and
  BOOT does nothing. The Wi-Fi screen binds it to
  `TextEdit.passphrase-valid`, so only a valid password can be sent; no
  warning is shown.

## Consequences

- Every owner must route `typed` and `erased` through `theo-text`; a
  screen that appends directly loses the length limit.
- Every owner calls `reset()` when its screen opens (lowercase letters, ⇧
  lifted, text shown) and edits `text` within the callback: a deferred
  edit would let a fast second key read the old text.
- Tests cannot read accessible labels (ADR-0039): they find keys by element
  id and geometry.
- Adding uppercase accents or another layout means another page and more
  `.slint` literals (embedded glyphs).
