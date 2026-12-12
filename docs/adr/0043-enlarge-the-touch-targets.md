# ADR-0043: Enlarge the touch targets

- Status: Accepted; amends ADR-0037 (design system sizes); seen in the
  simulator, board check pending
- Date: 2026-12-12
- Related: t-312, ADR-0037 (design system), t-287 and t-288 (volume)

## Context

On the device (368×448 at about 322 ppi) the controls were too small to hit
reliably: the 56 px back disc sat alone in its header, the seek bar took
48 px, the transport buttons were 76×64 and the mini-player button 56 px.
Lecture in landscape leaves little height to grow the drawings themselves.

## Decision

- **Zones wider than the drawing.** A touch zone may overflow onto what takes
  no touch, never onto another control: the whole header goes back (the
  disc lights while it is pressed); in landscape, Lecture's top row
  (chevron, cover, title) reduces; the seek zone (56 px) reaches 24 px down
  over the times; the mini-player button reaches 12 px down and sideways, to the
  screen edges.
- **Larger drawings where they fit.** `Theme.touch-large` (72 px) for the
  transport and the expanded episode row's buttons (row 224 px); −15/+30
  96×72, play/pause 88 (72 in landscape); volume buttons and bar 64; the
  mini-player band 80 px with a 64 px button (32 px icons, as in Lecture).
  The transport spacing drops from 24 to 16 px to make room.

## Alternatives

- Grow every drawing to 72 px: Lecture overflows in landscape.
- One global scale factor: shrinks text room everywhere, for controls that
  already fit.

## Consequences

- A banner (t-244) has no room for a row of its own in Lecture: it takes
  the place of the header's title in portrait, of the title's second line
  in landscape (t-319); Lecture keeps its sizes. (First shipped as a
  banner row with a 64 px cover and transport; t-319 replaced it.) A tap
  on the banner does nothing; only its close target acts.
- Portrait Lecture is tight: a few px between the transport and volume
  rows; a new row there needs room taken elsewhere.
- Taps on a header title now go back; a future tappable header element
  must sit above the back zone (as the alarm chip would on the Library,
  which has no back).
- Regression tests in `tools/theo-sim/src/ui_tests.rs` pin the overflowing
  zones (header, landscape top row, seek with its bound above the transport,
  mini-player corner); the drawing sizes themselves are not tested.
- The seek reach (24 px) relies on the times row being at least that tall,
  and the landscape top-row zone on that row's geometry.
