# Forget an away network Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every stored Wi-Fi network can be forgotten from the Wi-Fi screen, including one the last scan did not find.

**Architecture:** `theo-wifi` `View` gains `away` (stored networks absent from the last completed scan). `Shown.rows` appends them with `bars: 0`. The Slint row renders `bars == 0` as out of range. No new Slint member; the simulator follows through the shared `Shown`.

**Tech Stack:** Rust no_std (`theo-wifi`, heapless), Slint 1.18, theo-sim (host, testing backend).

**Spec:** `docs/superpowers/specs/2026-12-18-forget-away-network-design.md`

## Global Constraints

- `View.away`: `heapless::Vec<Away, MAX_KNOWN>`; excludes the joined network and the one being tried; most recent first; empty until a first scan completed; a rescan keeps the previous result until it ends (a failed scan keeps it too).
- `Shown.rows`: `heapless::Vec<Row, { MAX_NEARBY + MAX_KNOWN }>`; away rows after nearby rows, `known: true`, `bars: 0`.
- UI copy: « Hors de portée », « Oublier ». Name in galet. Tapping an away row does nothing. Forget = existing `wifi-forget(ssid)`.
- Side-by-side `*_tests.rs`, `// Regression (t-389): ...` tags (ADR-0007). No ADR. Commit trailer `Review-waived: covered by the final whole-branch review`, no Co-Authored-By.

## Review Focus

- Stored network also in the scan result: no away row (no duplicate).
- Joined or being-tried stored network, not in scan: not away.
- Before any scan completed: no away row (not "hors de portée" at boot).
- Failed scan after a good one: previous away list kept.
- Forgetting an away row removes it in the next view; forgetting every row leaves "Aucun réseau trouvé" coherent.

---

### Task 1: theo-wifi view and rows

**Files:**
- Modify: `crates/theo-wifi/src/nearby.rs` (add `Away`), `session.rs` (`View.away`, `Session.scanned`), `screen.rs` (`Shown`), `lib.rs` (export `Away`, `MAX_ROWS`)
- Test: `session_tests.rs`, `screen_tests.rs`, `nearby_tests.rs`; fix `View {..}` literals in `screen_tests.rs` and `tools/theo-sim/src/bind_wifi_tests.rs`

**Interfaces:**
- Produces: `pub struct Away { pub ssid: Ssid, pub security: Security }`; `View.away`; `pub const MAX_ROWS: usize = MAX_NEARBY + MAX_KNOWN` in `screen.rs`; `Row.bars` doc "0 when out of range".

- [ ] Step 1: tests in `session_tests.rs`: `view_away_lists_known_absent_from_scan`, `view_away_empty_before_first_scan`, `view_away_excludes_current_and_attempt`, `view_away_most_recent_first`, `view_away_kept_when_scan_fails`, `view_away_drops_forgotten_network`; in `screen_tests.rs`: `shown_away_rows_follow_nearby_with_zero_bars` (known true, secured from security, rejected from `view.rejected`).
- [ ] Step 2: run `just test` for theo-wifi; expect compile failure.
- [ ] Step 3: implement `Session.scanned: bool` (set in `scan_done`), `View.away` built in `view()` from `known.iter().rev()` filtered by `scanned`, not in `last_seen` (any security; a stored network seen as Unsupported counts as seen), not `current`, not attempt ssid. `Shown::of` pushes away rows after nearby rows; `Row.bars` 0.
- [ ] Step 4: tests pass.
- [ ] Step 5: commit `feat(wifi): list stored networks out of range in the view (t-389)`.

### Task 2: Wi-Fi screen row, contract, docs, simulator

**Files:**
- Modify: `ui/pod.slint` (wifi-networks comment), `ui/screens/wifi.slint`, `docs/design/README.md` (Wi-Fi paragraph), `tools/theo-sim/src/backend_wifi.rs` (boot store also holds the away `Bureau`), `src/wifi_ui.rs` only if it needs a change
- Test: `tools/theo-sim/src/ui_wifi_tests.rs`, `bind_wifi_tests.rs`

- [ ] Step 1: UI tests: `wifi_away_row_shows_out_of_range_and_forget` (row Bureau exists, forget works), `wifi_away_row_tap_does_nothing` (calls unchanged), `wifi_forget_away_row_removes_it` (forget Bureau; row gone after sync), bind test `bind_wifi_away_row_has_zero_bars`. Existing tests adapt to the extra stored row.
- [ ] Step 2: run, expect failures.
- [ ] Step 3: slint: row with `bars == 0` ignores the tap in `choose`, name in galet, « Hors de portée » (TextSmall, galet) replaces `SignalBars`; no lock icon unless secured (kept). Sim: `Bureau` stored, not in AIR.
- [ ] Step 4: `just fmt/check/test/lint/build` green.
- [ ] Step 5: commit `feat(ui): forget a stored Wi-Fi network out of range (t-389)`.
