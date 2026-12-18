# Two-level keyboard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Replace the 5 x 4 keyboard with a two-level (group, then character) 3 x 4 keyboard whose field is a Slint `TextInput` fed by window key events, as one reusable component.

**Architecture:** `ui/components/keyboard.slint` holds the field (`TextInput`), the two levels and the touch partition. A key tap emits `key(string)` / `erase()`; the owner forwards to `Pod.keyboard-key` / `Pod.keyboard-erase`; a Rust bridge (firmware `src/keyboard_ui.rs`, theo-sim `bind_keyboard.rs`) queues and dispatches `WindowEvent::KeyPressed/KeyReleased` after the current handler returns (firmware: drained in the UI-loop pass before rendering, no re-entrant `dispatch_event`).

**Tech Stack:** Slint 1.18, Rust no_std firmware, theo-sim host tests (i-slint-backend-testing).

**Spec:** `docs/superpowers/specs/2026-12-18-two-level-keyboard-design.md`

## Global Constraints

- Keys >= 55 px high and >= 110 px wide; 3 columns x 4 rows, gaps `Theme.s1`.
- No two key touch areas overlap; no dead zone inside the keyboard (outer columns reach the screen sides, bottom row reaches `reach`).
- Keys act on release; press within 25 ms of the previous release is ignored; ⇧ double tap within 400 ms locks; ⌫ hold >= 500 ms clears (and the release erases nothing); idle clear after 60 s.
- Max length enforced by the owner (`max-length`, Wi-Fi 64); `ready` defaults to true; ✓/BOOT dimmed unless `ready`.
- No unbounded wait in the UI loop (ADR-0009); never re-enter `dispatch_event`.
- Regression tests tagged `// Regression (t-390): ...`, side-by-side `*_tests.rs`.
- Text literals only through `Text*` components with literal font sizes (software renderer glyph embedding).

## Review Focus

- Password of 20 mixed characters types without error (test in Task 1).
- Tap on every pixel of the grid hits exactly one key (Task 1).
- Cursor moved by a tap in the field, then typing inserts there (Task 1).
- BOOT with the field focused fires `accepted` once and not twice via the root scope; PWR bubbles (Task 2).
- Refused password reopens with text kept and cursor at the end (Task 2).

---

### Task 1: Keyboard component, sim bridge, gallery

**Files:**
- Modify: `ui/components/keyboard.slint`, `ui/pod.slint` (add `keyboard-key(string)`, `keyboard-erase()`; drop `TextEdit.append/erase`), `tools/theo-sim/ui/gallery.slint`, `tools/theo-sim/src/bind_keyboard.rs`, `tools/theo-sim/src/ui_keyboard_tests.rs`, `tools/theo-sim/src/ui_keyboard_touch_tests.rs`
- Test: same test files

**Interfaces:**
- Produces: `Keyboard { in secret, ready, reach, wide, max-length, placeholder; in-out text; callbacks key(string), erase(), accepted(), cancelled(); public functions boot(), pwr(), reset() }`; Rust `bind_keyboard::Keys::connect(pod: &Pod, window: Weak<impl ComponentHandle>)` queuing key events, drained by a zero-delay timer.

- [ ] Step 1: write tests (rewrite `ui_keyboard_tests.rs`): `keyboard_types_a_20_character_mixed_password`, `keyboard_touch_areas_do_not_overlap` and `keyboard_no_dead_zone` (Regression t-390, portrait and landscape, enumerating `KeyCap::touch`), `keyboard_space_does_not_catch_row_below` (Regression), `keyboard_cursor_moves_in_field` (Regression), shift once/lock/lift, 25 ms debounce, backspace tap/hold-clear, level 2 empty cell acts as back, group 4 `0` cell, idle clear, eye toggles masked, `ready` gates ✓, key size minimums.
- [ ] Step 2: run, expect fail (`cargo test -p theo-sim ...`).
- [ ] Step 3: implement component and bridge; gallery page 6 shows it.
- [ ] Step 4: run, expect pass. Commit.

### Task 2: Wi-Fi screen and firmware bridge

**Files:**
- Modify: `ui/screens/wifi.slint` (keyboard part only), `ui/main.slint` if needed, `src/main.rs`, `src/wifi_ui.rs`, `src/pod.rs`, new `src/keyboard_ui.rs`, `tools/theo-sim/src/ui_wifi_tests.rs`, `tools/theo-sim/src/main.rs`, `tools/theo-sim/src/bind_wifi*.rs` as needed

**Interfaces:**
- Consumes: Task 1's `Keyboard` and `Pod.keyboard-key/erase`.
- Produces: firmware `keyboard_ui::Queue` (`push`, `drain(&Window)`), drained after events and after timers, before rendering.

- [ ] Step 1: update wifi tests (type via `Keyboard::` keys with time advance); add `wifi_boot_on_keyboard_accepts_once` and `wifi_pwr_on_keyboard_closes` and refused-password-cursor-at-end tests.
- [ ] Step 2: fail; Step 3: implement; Step 4: pass; commit.

### Task 3: ADR and docs

**Files:** create `docs/adr/0056-two-level-keyboard.md`; update status lines of ADR-0049 and ADR-0054, `docs/adr/README.md`, `docs/design/README.md` section 6 and the Wi-Fi paragraph.

- [ ] Write, run `just fmt check test lint build`, commit.
