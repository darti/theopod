# ADR-0075: Two pages on the Accueil, with Wi-Fi and power off

- Status: Accepted; tried on the board by the user on 2026-12-24
- Date: 2026-12-24
- Related: t-495; amends ADR-0058 (the Accueil and its tiles); ADR-0008,
  ADR-0035 and ADR-0039 (stop and wake), ADR-0074 (Wi-Fi off)

## Context

The Accueil's four tiles fill the screen. It needs two more buttons, one
that switches Wi-Fi and one that turns the pod off. Smaller tiles would be
hard for a child to hit, and more rows would hide them under the fold.
A banner also took a row, which pushed the tiles down, and in landscape
made the grid scroll.

## Decision

- **Two pages, a horizontal swipe apart.** The four tiles stay on the
  first; Wi-Fi and Éteindre are on the second. Two dots show the page. The
  strip follows the finger; a release past 48 px turns the page, anything
  less springs back.
- **A banner never moves the tiles.** On the Accueil it shrinks to an icon
  and a word or two left of the clock (`NoticeChip`), where the other
  screens have the house. They keep the whole sentence and its close
  target. The vertical scroll goes: the tiles always fit.
- **`SwipeGestureHandler`, not a `Flickable`,** which has no snapping. It
  takes swipes every way on every page: an unhandled one (past the last
  page, or vertical) would end as a tap on the tile below, and could turn
  the pod off.
- **Every visit starts on the first page**, and BOOT on the second returns
  to it: BOOT never acts on a tile out of sight, and never cuts the Wi-Fi
  or the pod.
- **Éteindre is BOOT held.** `Pod.power-off` signals `watch_button`, which
  leaves its loop by the long press's path: same sleep budget, same wake by
  BOOT or an armed alarm. No confirmation: BOOT undoes it.
- **Tiles take dark tints of the palette** under a bright icon: lagon for
  Podcasts and Wi-Fi on, corail for a set alarm and Éteindre, galet for
  Paramètres. Bright fills were tried and were too flashy.

## Consequences

- Slint holds a press back 100 ms for the swipe, so a held tile lights up
  slightly later. A tap still acts on release.
- Corail also marks Éteindre, which is not an alert (ADR-0044): an accepted
  exception, for the one button that stops everything.
- A notice that can be closed is closed from another screen, not from the
  Accueil.
- Both pages are instantiated while the Accueil shows, two tiles more.
- Not checked separately on the board: Éteindre with an armed alarm. The
  swipe's frame rate was not measured.
