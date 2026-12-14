# ADR-0039: Navigate the UI with BOOT and PWR

- Status: Accepted; amends ADR-0008 (BOOT acts on release)
- Date: 2026-12-06
- Related: t-241, t-243, ADR-0008 (BOOT), ADR-0034 (`Pod` contract),
  ADR-0035 (PWR), ADR-0037 (design system)

## Context

Step 2 of the UI (t-243) brings the Library, Episodes and Lecture screens on
the existing `Pod` contract. The pod has two buttons and a touch panel. The
design spec (`docs/design/README.md`, "Focus et boutons") gives each screen
a default focus, BOOT short = Enter on the focused element, PWR short =
Back (screen off on the Library). BOOT reaches Slint as Return; PWR has no
UI path yet (the AXP2101 key is polled by the firmware, ADR-0035). Slint
functions have no loops, and the contract has no clock, no cover image and
no screen-off callback.

## Decision

- **Keys:** Return is BOOT, Escape is short PWR. Both act on release, and
  only after their own press (a long BOOT press puts the pod to sleep and
  sends only the press, ADR-0008). The simulator's PWR button and Escape in
  the control window and in the device window send an Escape press and
  release to the device window, through the same sleep gate as the other
  keys. The firmware must forward a short PWR press the same way (t-256).
- **Navigation is UI state** in `MainWindow`: the current screen and where
  Lecture goes back to. Library → Episodes (a show), Episodes → Lecture
  (Lire), Library → Lecture (mini-player); PWR and the ← / chevron go back.
  Each screen keeps its focus, exposes `activate()` for BOOT, and Episodes a
  `collapse()` that PWR tries first. Focus and the open row are list
  indexes, clamped to the current list length and moved off a button the
  episode no longer enables (keying them by id: t-257).
- **Focus:** BOOT has no "next", so focus moves by touch (the touched
  control) and by scrolling (the first fully visible row). Defaults follow
  the spec; Episodes' default is the first unplayed, downloaded episode,
  else the first row. Écouté collapses its row: the next enabled button
  can be Réveil, and the BOOT right after Écouté must not toggle the alarm
  (a later BOOT re-expands the row on Lire or Réveil by design). An
  Episodes screen with no rows yet (empty show, list not loaded) has
  nothing to act on; its special states belong to t-244.
- **Screen off (PWR on the Library) is a black overlay**: playback goes on,
  and any button or touch relights the screen without acting; a ringing
  alarm relights it too.
- **The alarm screen (t-337) takes the keys over every screen** while the
  alarm rings or is snoozed: BOOT stops it, PWR snoozes it while it rings
  (the one exception to PWR = Back) and blanks the screen while snoozed.
  The panel stays powered until the contract gets a screen-off callback
  (t-262).
- **Lookups over `Pod` lists are unrolled pure functions** (`Lookup`, in
  `ui/screens/lookup.slint`), bounded by the contract's 50 rows: the opened
  show, Wake-playlist membership and the default episode. Rows show the
  episodes of the opened show only once `Pod.episodes` has caught up (the
  backend applies `select-show` at its next update).
- **Components are split by family** under `ui/components/` (t-254);
  `ui/components.slint` re-exports them. Screens live in `ui/screens/`.

## Consequences

- A contract list longer than 50 rows would break the lookups silently;
  the bound lives in `ui/pod.slint` and both must change together (a
  test pinning it, and the per-row lookup cost: t-263).
- Missing data stays out of the UI and is reported: the status-bar clock
  (empty, t-261; the contract carries it since ADR-0050), the cover (placeholder tile), screen-off (overlay only), the
  alarm chip's target (Réveil screens, a later step).
- Navigation has headless tests in theo-sim (`ui_tests.rs`, Slint testing
  backend with the software renderer): BOOT and PWR drive `MainWindow` and
  the tests check the `Pod` calls. They cannot read texts: theo-sim's
  Slint has no `accessibility` feature, so labels are checked by eye. All
  three screens stay instantiated while hidden, which keeps
  their focus and scroll; their heap and CPU cost is to measure (t-258).
- Until the firmware forwards short PWR (t-256), the device has no PWR:
  Back is touch only (← and the Lecture chevron), and screen-off is
  simulator only.
- Titles depart from the spec, which `docs/design/README.md` notes: the
  mini-player title is 24/500 (no 24/600 text style), one elided line in
  the landscape rail (word-wrap broke words wider than 156 px), and long
  Lecture titles elide after 2 lines (the 96 px cover height)
  instead of the spec's 3 lines and marquee,
  which would need a continuous animation (ADR-0037 caps them at 200 ms).
