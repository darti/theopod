# ADR-0058: Home screen as the root of navigation

- Status: Accepted; board check pending
- Date: 2026-12-19
- Related: t-428; ADR-0034 (UI contract), ADR-0037 (design system and
  icons), ADR-0008 (BOOT), ADR-0042 (show levels), ADR-0053 (erase)
- Spec: `docs/superpowers/specs/2026-12-19-home-screen-design.md`

## Context

The Library was the root screen and its 56 px header carried everything:
the title, a gear to Paramètres and a chip with the next alarm that opened
Réveil. In portrait the chip had to shrink to its icon, and the header
differed from every other screen's "← Title". Reaching Réveil or
Paramètres meant going through the Library, and a child had to hunt for
the right small button.

## Decision

- **A new root screen, the Accueil (`ui/screens/home.slint`).** Four large
  tiles on a 2-column grid: Podcasts, Réveil, Lecture, Paramètres. The
  navigation is a star: every module goes back to the Accueil (PWR or its
  header). Lecture goes back to where it was opened from (Accueil,
  Podcasts or Épisodes). Boot and wake-up land on the Accueil; erasing all
  episodes returns to it; unfollowing a show returns to Podcasts; an alarm
  stopped from a ring still opens Lecture.
- **The tiles keep what the Library header showed.** Réveil shows
  `NextAlarm.label` (ringed in corail at low-battery risk); Lecture shows
  play/pause, the title and a progress bar while something plays, and is
  inert and unfocusable otherwise; Podcasts carries the badge. The grid
  scrolls vertically and follows the focus, so more tiles can be added as a
  model entry (`[HomeTile]`) without shrinking the others.
- **BOOT and PWR.** The focus starts on Lecture if something plays, else
  Podcasts; BOOT opens the focused tile (on Lecture it opens the screen, it
  does not pause). PWR on the Accueil blanks the screen, which is what the
  Library did. The focus does not move between tiles: the device has only
  BOOT and PWR, with no navigation keys, so the focus stays on the default
  one (Lecture if something plays, otherwise Podcasts). This deliberately
  departs from the spec line "Le focus passe d'une tuile active à l'autre".
  Waking a blank screen (BOOT or touch) relights what was lit, and the
  Accueil follows from PWR going home; the one exception is the snoozed
  alarm: PWR blanks the snooze screen, and waking returns to it, since BOOT
  there ends the snooze.
- **The Library becomes "← Podcasts".** Same header as every screen; the
  gear and the chip are removed, and with them the `Header` root-screen and
  no-back modes and the chip's `touchable` and `compact` modes.
- **`Pod.unplayed-total`** (`ui/pod.slint`, ADR-0034): the sum of
  `Show.unplayed`. Slint cannot sum a model, so the backend (firmware
  `src/pod.rs`, simulator `bind.rs`) sets it wherever it sets `shows`.
- **Icons at 48 and 64 px** (`tools/ui-icons/generate.py`, ADR-0037). In
  landscape the icon sits above the label at 48 px: "Paramètres" at 26/600
  does not fit beside an icon in 202 px.

## Alternatives considered

- **B: the same screen without a number on Podcasts, contract unchanged.**
  Rejected: the Accueil would lose the "something new" signal the Library
  badge gave at a glance, for the price of one contract field.
- **Keep the Library as the root and add a tile row.** Rejected: it keeps
  the overloaded header, the problem this ADR removes.

## Consequences

- Every module is one press from the Accueil; Réveil and Paramètres are one
  tap from it instead of a small button in the Library header.
- Reaching an episode takes one more tap than before (the Accueil, then
  Podcasts); resuming playback and reading the next alarm take no more.
- `Pod` gains a field: both backends must set it; a host test checks the sum.
- `TextHeadline` (30 px) and `Theme.titre` are removed with the Library's
  header, and 30 px leaves the embedded Nunito 600 sizes.
- The status bar carries a house (left, hidden on the Accueil and while an
  alarm rings or is snoozed) that returns to the Accueil from any depth; its
  hit area is a screen-corner target below `touch-min`. The network icon moves
  to the right group, before the battery.
- Board check pending: tile sizes and touch on the real panel.
