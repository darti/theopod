# ADR-0060: Rare screens built on demand

- Status: Accepted
- Date: 2026-12-19
- Related: t-343, t-428; ADR-0034 (UI contract), ADR-0052 (unfollow),
  ADR-0053 (erase), ADR-0056 (keyboard), ADR-0059 (search)

## Context

`ui/main.slint` declared every screen once, all the time, each shown by
`visible: root.screen == Screen.X`. Slint embeds every such sub-component
in the `InnerMainWindow` struct, so the generated
`InnerMainWindow::new` (`Self::default()` of that struct plus the inlined
init) grows with every screen. On Xtensa its literal pool must lie within
reach of every `L32R` of the function: 262141 bytes back.

Merging the Accueil (t-428) with Ajouter une émission (t-343) pushed the
farthest `L32R` of `new` to -266228 bytes: the firmware stopped linking
(`relocation R_XTENSA_SLOT0_OP out of range`). Each branch alone linked.
`-mtext-section-literals` links but breaks `tools/frame-check.py`; no
compiler or linker flag is changed.

## Decision

- **Three rarely shown screens are built only while shown**, with
  `if root.screen == Screen.X: x := X { … }`: Ajouter une émission
  (`Search`), Supprimer tous les épisodes (`EraseAll`) and Ne plus
  suivre (`Unfollow`). Slint makes each a separate component whose
  struct and init live outside `InnerMainWindow::new`, created when the
  screen opens and dropped when it is left.
- **The window never calls into them by id.** `EraseAll` and `Unfollow`
  only raise callbacks, unchanged. `Search` keeps its state in its
  global `SearchScreen` (`asking`, `query`, and now `sent`, the last
  query sent) with public functions `open`, `boot`, `pwr`, `accept`,
  `send`, `close-keyboard`: the window calls them for BOOT, PWR, the
  alarm and leaving the screen, synchronously (a `changed` handler in the
  screen would run only on a later event-loop iteration). The screen
  itself only scrolls its list back to the top when the keyboard reopens
  from the query row.
- **The rest stay permanent.** Wi-Fi keeps an attempt's state across its
  keyboard and is called by id (`open`, `boot`, `pwr`,
  `leave-for-home`, `close-keyboard`); the alarm editors are opened by id
  with arguments. They are the next candidates if `new` grows again,
  with their state moved to a global the same way.

## Consequences

- `InnerMainWindow::new` (measured on the linked ELF, over the `l32r`
  of the function): before, more than 226 KB of code and its farthest
  `L32R` at -266228 (4087 bytes out of reach); with Search and EraseAll
  built on demand, 200233 bytes and 31689 bytes of headroom; with
  Unfollow too, 182900 bytes and the farthest `L32R` at -208604, 53537
  bytes within reach.
- Behaviour is unchanged: `SearchScreen.open()` resets `query` and `sent`
  on every entry and PWR clears `sent`; whatever the global keeps after
  another exit (the status-bar house) is never read while the screen is
  closed, as with the permanent instance before. The keyboard closes on
  any screen change; the other two screens have no state. Ajouter une émission's query row, tapped, now scrolls the
  list to the top before the keyboard opens rather than when the query is
  sent; the row is at the top of the list, so the list was there already
  or within a row of it.
- Ui tests find these screens' elements only while they are shown, as
  before for anything under `if`.
- Opening one of the three screens allocates its component on the heap;
  leaving frees it.
- A new screen should be added the same way unless it must keep state
  across being left or be called by id; adding a permanent one needs the
  `new` margin checked again (`l32r` offsets of
  `InnerMainWindow::new` against -262141).
