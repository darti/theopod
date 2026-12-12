# ADR-0044: Coral marks what needs attention

- Status: Accepted; amends ADR-0037 (design system), ADR-0042 (badge colour)
- Date: 2026-12-12
- Related: t-315, ADR-0037, ADR-0042 (period badges)

## Context

The design system kept corail for the alarm and for alerts (low battery,
failed download, unknown time). The alarm is still sim-first and alerts are
rare, so in daily use the screens showed only lagon on black: nothing drew
the eye to new episodes, and the UI read as monochrome.

## Decision

- **Corail is "what needs your attention"**: what is new, the alarm and
  alerts. Lagon stays "what you can do": action, focus, progress.
- **Unplayed badges are corail** (`Badge`, Library, Years, Months), with
  nuit digits. A badge counts the episodes not marked played.
- **A never-started episode gets an 8 px corail dot** at the start of its
  meta line: not played, `position-s == 0`, download not failed (queued and
  downloading episodes included). A started, unplayed episode counts in the
  badge without a dot: the two counts can differ.
- **The status bar clock stays as it is** (écume, corail while unknown): it
  is always on screen, so corail there would mark nothing.
- Alerts keep their icon (⚠, battery, SD card), so they are not told apart by
  colour alone.

## Consequences

- Corail now appears on the root screen as soon as something is new, next
  to the lagon mini-player button.
- A warm surface (`braise`, #402820) for the alarm cards stays open, to be
  judged on screen.
