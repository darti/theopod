# Keyboard With Half-Alphabet Pages Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the 6/8-column keyboard grid by a 5 × 4 grid with
half-alphabet letter pages and three symbol pages, with keys about 67×64 px
and a bottom row whose touch area reaches the screen edge.

**Architecture:** Only `ui/components/keyboard.slint` changes behaviour; its
public interface (`wide`, `text`, `placeholder`, `secret`, `ready`, `typed`,
`erased`, `accepted`, `cancelled`, `boot()`, `pwr()`, `reset()`) stays, plus
one new input `reach`. Owners (`ui/screens/wifi.slint`, theo-sim gallery)
pass `reach`. `ui/pod.slint` (ADR-0034 contract) is untouched. Tests in
theo-sim follow the new pages.

**Tech Stack:** Slint 1.18, theo-sim (`i_slint_backend_testing`, speculoos).

**Spec:** `docs/superpowers/specs/2026-12-17-keyboard-halves-design.md`
(Oku: t-380; Task 1 = t-385, Task 2 = t-386)

## Global Constraints

- Grid: 5 columns × 4 rows in both orientations; gaps `Theme.s1` (4 px);
  side margins `Theme.list-margin` (8 px); field 56 px (48 px when `wide`).
- Every printable ASCII character and é è ê à ç ù ô î keep a key.
- Letters stay alphabetical; the keyboard opens (and `reset()` returns) on a–m.
- ⇧: one capital, second tap locks (lagon outline), third lifts; survives a
  half change (locked or not); going to a symbol page lifts an unlocked ⇧ and
  keeps a locked one (no ⇧ key there, the lock shows again on the letters).
- Keys act on release; ⌫ repeats while held (unchanged).
- NEVER add an unbounded wait in the UI loop (ADR-0009).
- Commits: Conventional Commits with `(t-380)`, explicit paths (no `-a`),
  trailer `Reviewed-by: …` (after `/review`) or `Review-waived: <reason>`,
  no Co-Authored-By.
- Tests: speculoos `assert_that!` only; names `keyboard_<scenario>_<result>`;
  regression tests tagged `// Regression (t-380): …` (ADR-0007).

## Page contents and cells (decided here)

`sheet`: 0 a–m, 1 n–z, 2–4 symbols. Cells are numbered 0–19 row by row.

| Sheet | Character keys (`key`, cells 0…) | Controls |
|---|---|---|
| 0 | `a`…`m` (13) | 13 `shift` ⇧, 14 `half` « n–z », 15 `page` « 123 », 16–18 `space`, 19 `ok` |
| 1 | `n`…`z` (13) | 13 `shift` ⇧, 14 `half` « a–m », 15 `page` « 123 », 16–18 `space`, 19 `ok` |
| 2 | `1 2 3 4 5 6 7 8 9 0 . , - _ @ ! ?` (17) | 17 `half` « 2/3 », 18 `page` « abc », 19 `ok` |
| 3 | `' # & * + / : ; = $ % ( ) ~ ^ \ \|` (17) | 17 `half` « 3/3 », 18 `page` « abc », 19 `ok` |
| 4 | `[ ] { } < > " ` é è ê à ç ù ô î` (16) | 16 `space` (1 cell), 17 `half` « 1/3 », 18 `page` « abc », 19 `ok` |

Control cells are fixed, never computed from `keys.length`. Transitions:
- `half` on 0/1: toggles 0 ↔ 1 and writes `last-half`; ⇧ unchanged.
- `half` on 2/3/4: 2 → 3 → 4 → 2; ⇧ unchanged.
- `page` on 0/1: goes to 2, lifts an unlocked ⇧. `page` on 2–4: goes to
  `last-half`.
- `reset()`: `sheet = 0`, `last-half = 0`, `caps = 0`, `hidden = false`.

Geometry:
- `grid-top = field-height + Theme.s2`
- `key-w = (width - 2 * list-margin - 4 * s1) / 5`
- `key-h = min(64px, (height - grid-top - 3 * s1) / 4)`
- `space` width: `3 * key-w + 2 * s1` on letter sheets, `key-w` on sheet 4.
- `slack = max(0px, height - (grid-top + 4 * key-h + 3 * s1))`: the room
  left under the bottom row (8 px in portrait).
- Every `KeyCap` in the grid gets `pad: Theme.s1 / 2` (touch areas of
  neighbours meet in the middle of the gap). Bottom-row cells (15–19) get
  `reach: root.reach + root.slack`. The field's eye and ⌫ keep `pad: 0`.

## Review Focus

- A tap in the strip under the bottom row (slack + `reach`, 16 px in
  portrait) must hit the key above it, on every bottom-row key, in both
  orientations, from both owners.
- A tap 1 px inside a gap must hit exactly the nearer key.
- ⇧ (one-shot and locked) across a half change, and around a symbol trip.
- `reset()` after n–z or a symbol page returns to a–m.
- Wi-Fi landscape: keys ≥ 48 px even after a refused password.

---

### Task 1: 5 × 4 keyboard with half pages, symbol pages and wider touch areas

**Files:**
- Modify: `ui/components/keyboard.slint` (grid, sheets, `KeyCap.pad`/`reach`,
  header and `wide` comments updated to t-380)
- Modify: `ui/screens/wifi.slint` (pass `reach`; `keyboard-failure` line only
  when `!root.wide`)
- Modify: `tools/theo-sim/ui/gallery.slint:320` (pass `reach`)
- Test: `tools/theo-sim/src/ui_keyboard_tests.rs`; new
  `tools/theo-sim/src/ui_keyboard_touch_tests.rs` if the first passes 500
  lines; `tools/theo-sim/src/ui_wifi_tests.rs`

**Interfaces:**
- Produces: `Keyboard.reach: length` (in, default `0px`): the owner's margin
  between the keyboard's bottom and the screen edge. Comment it like
  `RoundButton.reach` (`buttons.slint:100-103`). Both owners pass
  `Theme.list-margin` (their keyboard ends `list-margin` above the window
  bottom).
- `KeyCap`: `in property <length> pad`, `in property <length> reach`;
  `PressArea` at `x: -pad; y: -pad; width: width + 2*pad;
  height: height + 2*pad + reach`.
- Element ids: `Keyboard::key`, `shift`, `half`, `page`, `space`, `ok`,
  `backspace`, `eye`. `shift` only on sheets 0/1; `space` on 0, 1, 4.

- [ ] **Step 1: Test helpers**

In `ui_keyboard_tests.rs`: constants `HALVES: [&str; 2] = ["abcdefghijklm",
"nopqrstuvwxyz"]` and `SYMBOL_PAGES: [&[&str]; 3]` (table above). `Gallery`
tracks `sheet: Cell<usize>` and `last_half: Cell<usize>`, mirroring the
transitions above; tests never tap `half`/`page` raw but through
`Gallery::half()`, `page()`, `reset()` (which resets both cells).
`Gallery::type_char(c: char)` routes from any sheet: letters → the right half
(with `shift` before a capital), symbols → `page` then `half` until the right
symbol sheet, `' '` → `space`; it panics with the char if nothing types it.
`keys_fit(gallery, size, ids: &[&str])` asserts `count(id) == 1` before
reading each rect; expected key counts come from `HALVES`/`SYMBOL_PAGES`.

In `ui_wifi_tests.rs`, `type_text` keeps the same tracker (half and sheet in
`Cell`s on the helper, reset when the keyboard opens) and maps a–m, n–z and
digits; it panics on any other char.

- [ ] **Step 2: Rewrite existing tests**

- `keyboard_keys_are_at_least_48_px_{portrait,landscape}`: walk all 5 sheets.
- `keyboard_types_every_printable_ascii_character`: types the 95 printable
  ASCII and 8 accents via `type_char`, asserts the exact string in order.
- `keyboard_key_order_{portrait,landscape}`: per sheet, key `i` is the table's
  `i`-th character.
- `keyboard_shift_drops_on_page_change`: shift, page, page, `a` → "a".
- `keyboard_reset_on_entry_returns_to_lowercase_letters`: half (n–z), lock ⇧,
  page, half (sheet 3), leave and re-enter the page → key 0 types "a".
- `keyboard_backspace_removes_an_accent_whole`: é from sheet 4.

- [ ] **Step 3: New tests**

```rust
#[test] fn keyboard_portrait_grid_has_five_columns_and_four_rows()
// keys 0..4 share y, key 5 lower; cells 0, 5, 10, 15 on 4 distinct y;
// key width >= 64.0; (key height - 64.0).abs() < 0.5
#[test] fn keyboard_landscape_grid_has_five_columns_and_four_rows()
// same rows/columns; key height >= 48.0; key 0 top > field bottom
#[test] fn keyboard_half_key_types_the_other_half()
// half -> key 0 "n"; half -> key 0 "a"
#[test] fn keyboard_half_label_names_the_next_sheet()
// labels: sheet 0 "n–z", 1 "a–m", 2 "2/3", 3 "3/3", 4 "1/3"
#[test] fn keyboard_shift_survives_a_half_change_then_lifts()
// shift, half, n, o -> "No"
#[test] fn keyboard_locked_shift_survives_halves_and_symbols()
// shift x2, half, n, page, 1, page, o -> "N1O"
#[test] fn keyboard_symbol_half_cycles_three_sheets()
// page: key 0 "1"; half: "'"; half: "["; half: "1"
#[test] fn keyboard_abc_returns_to_the_last_half()
// half, page, page, key 0 -> "n"; and without half -> "a"
#[test] fn keyboard_reset_returns_to_the_first_half()
// half, page, reset, page, key 0 -> "a"
#[test] fn keyboard_third_symbol_sheet_has_a_space()
// page, half, half, space -> " "
```

Touch tests (each tagged `// Regression (t-380): the bottom row and the gaps
missed taps on the board`), in both orientations:

```rust
#[test] fn keyboard_tap_under_each_bottom_key_hits_it_{portrait,landscape}()
// assert rect(ok).bottom + slack + 8.0 == window height (the premise);
// tap (centre x, window height - 1) under shift (no-op check: caps on),
// half, page, space, ok -> each acts (text/label/accepted count)
#[test] fn keyboard_tap_in_a_gap_hits_the_nearer_key()
// 1 px right of key 0 -> "a"; 1 px left of key 1 -> "b";
// 1 px below key 0 -> "a"; 1 px above key 5 -> "f"
#[test] fn keyboard_tap_outside_the_grid_types_nothing()
// 3 px left of key 0 (outside pad + margin? pad 2 < margin 8) -> ""
```

In `ui_wifi_tests.rs`:

```rust
#[test] fn wifi_keyboard_bottom_edge_tap_accepts_{portrait,landscape}()
// valid password typed, tap (centre x of ok, window height - 1) -> sent
#[test] fn wifi_landscape_refused_password_keeps_48_px_keys()
// refused password, keyboard reopens in landscape:
// count("Wifi::keyboard-failure") == 0, key height >= 48.0
#[test] fn wifi_password_crosses_halves_and_digits()
// type "az09" -> WifiScreen.password == "az09"
```

The existing portrait `keyboard-failure` test (`ui_wifi_tests.rs:450-458`)
stays and still passes.

- [ ] **Step 4: Run the tests to see them fail**

Run: `just test`. Expected: FAIL (no `Keyboard::half`, wrong key counts).

- [ ] **Step 5: Implement**

`keyboard.slint` per the tables above (`sheet`, `last-half`, `go()` lifting
an unlocked ⇧ only for sheets ≥ 2, `upper: sheet <= 1 && caps > 0`, fixed
control cells, geometry, `pad`, `reach + slack`); `wifi.slint` and
`gallery.slint` pass `reach: Theme.list-margin`; `wifi.slint` adds
`!root.wide &&` to the `keyboard-failure` condition.

- [ ] **Step 6: Verify**

Run: `just fmt`, `just check`, `just test`, `just lint`, `just build`.
Expected: all pass. Mutation check: set `pad` to 0 and `slack` to 0 in turn;
the touch tests must fail; restore.

- [ ] **Step 7: Look at it**

`just sim-static`: gallery page 4 and the Wi-Fi keyboard, both orientations,
every sheet; keys do not overlap the field.

- [ ] **Step 8: Commit**

```bash
git add ui/components/keyboard.slint ui/screens/wifi.slint tools/theo-sim/ui/gallery.slint tools/theo-sim/src
git commit -m "feat(ui): keyboard with half-alphabet pages and bigger keys (t-380)" -m "Reviewed-by: …"
```

### Task 2: Decision record and design spec

**Files:**
- Create: `docs/adr/0053-keyboard-half-alphabet-pages.md` (recheck the free
  number with `git ls-tree --name-only origin/main docs/adr/` before merging)
- Modify: `docs/adr/README.md` (rows for 0049 and 0053)
- Modify: `docs/adr/0049-on-screen-keyboard-contract.md` (status line; Pages
  bullet marked superseded)
- Modify: `docs/design/README.md` (section 6; Wi-Fi paragraph: landscape
  failure line)

- [ ] **Step 1: ADR-0053**, in the format of ADR-0051:
  `Status: Accepted`, `Related: t-380; supersedes the grid and pages of
  ADR-0049 (contract unchanged)`, `Spec: docs/superpowers/specs/2026-12-17-keyboard-halves-design.md`.
  Context (55×53 px keys, bottom row missed on the board), decision (5 × 4,
  halves, 3 symbol sheets, `pad`, `reach + slack`, `reach` a Keyboard input
  outside the `pod.slint` contract, landscape Wi-Fi failure line hidden),
  alternatives (bigger 6-column grid, phone keypad), consequences (one more
  tap per half change; OK's pad borders space/abc).
- [ ] **Step 2: ADR-0049 and the index**: 0049's status line gets "; grid and
  pages superseded by ADR-0053"; README rows for both.
- [ ] **Step 3: `docs/design/README.md`**: rewrite section 6 in French (5 × 4
  grid, 64 px keys, the sheet table, ⇧ across halves, touch areas over the
  gaps and down to the edge, gallery page 4); in the Wi-Fi paragraph, the
  failure line under the keyboard header is portrait-only.
- [ ] **Step 4: Verify** `just fmt` and `just lint` pass.
- [ ] **Step 5: Commit**

```bash
git add docs/adr/0053-keyboard-half-alphabet-pages.md docs/adr/0049-on-screen-keyboard-contract.md docs/adr/README.md docs/design/README.md
git commit -m "docs(adr): keyboard half-alphabet pages (t-380)" -m "Reviewed-by: …"
```
