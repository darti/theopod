# ADR-0037: UI design system for the software renderer

- Status: Accepted; amended by ADR-0043 (touch target sizes), ADR-0044 (corail)
- Date: 2026-12-06
- Related: t-241, t-242, ADR-0034 (simulator, `Pod` contract),
  ADR-0006 (rotation)

## Context

The podcast player and alarm UI needs one visual language for a 1.8″ AMOLED
read by an 11-year-old, in portrait (368×448) and landscape (448×368). The
firmware renders with Slint's software renderer: fonts are pre-rendered at
build time and the firmware's Slint features do not include
`software-renderer-path`, so `Path` elements draw nothing on the board
(the simulator, built with `std`, would hide that).

## Decision

- **The design spec is `docs/design/README.md`** (organic variant, with
  `tokens.json` and the reference screens in `docs/design/screens/`), and
  its tokens are `ui/theme.slint` (`Theme` global), kept as the designer
  delivers it: seven colours that round-trip through RGB565 unchanged
  (nuit, abysse, écume, galet, lagon, corail, contour #284850), a 4 px grid
  (16 px screen margin, 8 px in lists), radii 20 (banners), 24 (buttons,
  rows), 28 (cards) and the "leaf" shape (28 with a 10 px bottom-right
  corner), touch targets 64 (actions), 56 (Back, switches, volume), 48
  (Edit-mode ↑ ↓ × only), a 3 px focus ring, layout sizes. Flat fills and
  rounded corners only; animations of position or opacity, 160 ms (at most
  200 ms).
- **Text only through typed components in `ui/text.slint`** (`TextGrand`
  Fredoka 500/88, `TextGrandSmall` Fredoka 500/48, `TextHeadline` Nunito
  600/30, `TextTitle` Nunito 600/26, `TextBody` Nunito 500/24, `TextSmall`
  Nunito 500/20, `TextLabel` Nunito 600/20, `TextMeta` Fredoka 500/20,
  `TextCaption` Fredoka 500/18). Slint embeds glyphs only for *literal*
  `font-size` values, so each size is written once, as a literal, there;
  the `Theme` sizes document the scale but cannot drive a `Text`.
- **Fonts:** Nunito Medium and SemiBold, Fredoka Medium (OFL 1.1), static
  instances of the Google Fonts variable fonts; provenance, SHA-256 and
  licences in `ui/fonts/`. Embedding the font data in the firmware does not
  relicense the code, and the fonts stay under the OFL (its text ships with
  them); the licence review is manual, `cargo deny` sees only crates. Nunito Bold (700, `weight-bold`) is left out: no
  text style uses it and every imported face is embedded at every collected
  size. Digits are never bold (they bleed on the AMOLED). Windows set
  `default-font-family: "Nunito"`, otherwise Slint also embeds a system
  font.
- **Runtime characters:** Slint embeds ASCII and the characters of `.slint`
  string literals. `Charset` (an invisible text) lists the French letters
  and punctuation backend titles may use (é è à ç œ « » ’ … − · etc.).
  Other characters in titles render as the missing-glyph box. Neither font
  has "→": screens use the arrow icons.
- **Icons are SVG files, not `Path`:** `tools/ui-icons/generate.py` holds
  one table (24 grid, 2.5 stroke as `Theme.icon-stroke`, round caps, one
  colour) and writes `ui/icons/<size>/<name>.svg` plus the `Icons` global.
  SVGs are rasterised at build time at their intrinsic size, so each drawn
  size has its own file (24 everywhere; 32 and 48 for a few large ones) and
  `Icon` recolours them with `colorize`. The drawings are ours; the
  mockup's paths were not available.
- **Shapes without paths:** the download progress ring and the dotted
  "queued" circle are 16 round dots (`DotRing`); the battery is rectangles.
- **Base components in `ui/components/`** (re-exported by
  `ui/components.slint`; split in t-254) take plain values, never read
  `Pod`, and show four states (action on release): pressed (finger down
  and still inside, sliding off cancels both) turns a lagon fill écume, an
  abysse one galet, a list row abysse; focused draws a 3 px
  ring with a 3 px gap, écume around a lagon fill, lagon elsewhere;
  disabled is a nuit fill, contour outline and galet text (a disabled
  switch keeps its position). `StatusBar` shows the clock corail while it
  is not synchronised (`clock-known`).
- **`MainWindow` holds a `Charset {}` and sets `default-font-family:
  "Nunito"`**, as the gallery does, or the firmware embeds neither the
  accented glyphs nor Nunito (t-243).
- **Gallery:** `tools/theo-sim/ui/gallery.slint` shows every component and
  state; the simulator's *Galerie* button (`g`) opens it at the device size
  and orientation, and snapshots include it (`snapshot-gallery-…`). The
  firmware never imports it; pressed states are drawn there statically.

## Consequences

- Adding a text size means a new component, its entry in `FACES`
  (`build/fonts.rs`) and more flash; the nine sizes are the whole scale.
- Titles with characters outside `Charset` (emoji, non-Latin scripts) show
  boxes; extending it costs flash per face and size.
- Adding an icon or size means editing the generator and running
  `just ui-icons`.
- Flash cost (t-248, release build, `xtensa-esp32s3-elf-size -A`): the
  step-2 `MainWindow` (Charset, Nunito, icons, the three screens) against
  the earlier demo window adds 578 448 B of `.rodata` (pre-rendered glyphs
  and icons: 365 640 → 944 088 B) and 963 884 B of `.text` (generated UI
  code: 3 839 777 → 4 803 661 B), 1.47 MiB in all. `.data` grows by 128 B;
  RAM sections are unchanged.
- Flash and RAM across the whole UI (t-245, same build and tool; flash is
  the sum of the loaded sections, against the 16 MB app partition of
  ADR-0025):

  | Section | Before t-242 (`c6fdd22`) | After step 4 (`3668ce5`) | `main` (`1199455`) |
  | --- | ---: | ---: | ---: |
  | `.rodata` | 365 640 | 2 754 296 | 2 795 440 |
  | `.text` | 3 839 777 | 7 236 525 | 8 433 609 |
  | Flash in all | 4 323 865 | 10 110 621 | 11 353 225 |
  | `.data` + `.bss` | 190 392 | 196 560 | 201 440 |
  | `.stack` (core0) | 92 692 | 86 532 | 80 804 |

  The UI (steps 1 to 4) adds 5.79 MB of flash: 2.39 MB of `.rodata`, of
  which 2.32 MB are glyph bitmaps, and 3.40 MB of generated code. `main`
  adds what came after step 4 (keyboard, settings, handwriting), not only
  UI. Flash stood at 68 % of the 16 MiB partition before t-413 (59 % after,
  below). The core0 stack, the linker's
  remainder, lost 11 888 B to static RAM since t-242.
- Glyph bitmaps (generated `main.rs` on `main`): Slint rasterises each
  embedded face at every collected size (12, 18, 20, 24, 26, 30, 48, 88 px;
  12 is Slint's default, drawn by nothing), 750 to 772 KB per face; 88 px
  alone is 1.30 MB for three faces, although only Fredoka is drawn that
  large. Neither 1.18.1 nor 1.19.1 can choose sizes per face, so since
  t-413 `build.rs` rewrites the generated code to keep each face at the
  sizes `FACES` in `build/fonts.rs` lists (Fredoka 500: 18, 20, 48, 88;
  Nunito 500: 20, 24; Nunito 600: 20, 26, 30): `.rodata` 2 807 928 →
  1 281 552 B (−1.46 MiB), flash 67.8 % → 58.7 % of the partition, RAM
  unchanged. The rewrite reads a layout that is not a public API: checked
  on real 1.18.1 output, with the 1.19 family form taken from 1.19.1's
  generated code. A size a face lost renders with its next smaller kept
  size, or its smallest one when none is smaller, so larger (the renderer
  picks the largest size not above the request). Hence the build fails
  when Slint embeds a size no face of `FACES` lists or a listed size
  disappears, and `just test` fails when the `Text` styles of `ui/` (read
  by a text scan of the `.slint` files) differ from `FACES`, which covers
  a new style at a size another face already has and a `Text` left at
  Slint's 12 px default. Until t-412, two of the three
  faces were the same Nunito Medium: Slint 1.18.1 embeds the
  `default-font-family` query's face (Medium) under the last-imported
  path of that family and skips that file, so with SemiBold imported last
  it was never embedded and weight-600 text rendered as Medium on the
  board, not in the simulator. `ui/text.slint` now imports SemiBold
  before Medium, and the build fails unless the generated code embeds
  exactly Fredoka 500, Nunito 500 and Nunito 600 (`.rodata` +12 KB). The
  order is a workaround for 1.18.1 and the check is the guarantee: it
  verifies which faces are embedded, not that each `Text` uses one. The
  variable `Nunito[wght]` font would avoid the bug (one file, one face per
  weight used) but was not adopted, to keep the static instances and their
  provenance; revisit both at the next Slint upgrade.
- The gallery window and every window of the simulator keep a fixed size:
  the simulator restores it at each tick (it undoes the live-reload resize on
  Retina, and manual resizes too). Polling is a trade-off: a resize shows
  for up to one tick (250 ms); an event-driven fit is a backlog item.

### Deferred

- Automated rule checks (t-245 or later): no `Path`, literal font sizes only,
  RGB565-exact colours, actions on release only, disabled components never
  firing.
- `Banner` has no focused or disabled state; add them when a screen focuses
  one.
- Spec gaps reported to the designer: the README text gives the disabled
  contour as #283450 where the tokens say #284850 (the tokens win); the
  Lecture title at 22/600 is outside the type scale (screens use 26).
