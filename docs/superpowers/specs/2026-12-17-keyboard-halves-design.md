# Keyboard with half-alphabet pages (t-380)

## Why

On the board (after t-342), the on-screen keyboard is hard to use: keys of
about 55×53 px (4.3 mm, under the 64 px rule of `docs/design/README.md`) and
a bottom row that is very hard to hit. Touches near the bottom edge land
below what is drawn, as t-288 and t-329 found for other buttons; the
keyboard's bottom row has no `reach`. Users: an 11-year-old child (and a
parent) typing a Wi-Fi password, later a show name.

## Approaches

1. Same grid, bigger: touch areas over the gaps, bottom row down to the edge.
   About 59×60 px. Cheap, about 10 % gained.
2. **Chosen:** letters on two pages (a–m, n–z), a 5 × 4 grid. Keys about
   67×64 px in portrait. One more tap to change halves; alphabetical order
   keeps each letter easy to find.
3. Phone keypad (multi-tap): 12 keys of about 115×64 px, but slow and
   unfamiliar for a 12+ character password.

## Design

- One grid in both orientations: 5 columns × 4 rows, keys up to 64 px high
  (in landscape about 84 px wide, height whatever 4 rows leave). `wide`
  only keeps the field height (48 px in landscape).
- Letter pages, 13 letters each, then the controls:
  ```
  a b c d e          n o p q r
  f g h i j          s t u v w
  k l m ⇧ n–z        x y z ⇧ a–m
  123 [espace ] OK   123 [espace ] OK
  ```
- ⇧ keeps its rules (one capital, twice locks, lagon outline), and **survives
  a change of half**, so "N" is ⇧ then n–z then n. Going to the symbols lifts
  an unlocked ⇧ (as today).
- Symbols: the same 50 characters as today (digits, punctuation, ASCII
  symbols, é è ê à ç ù ô î) over 3 pages of 17 characters, cycled with one key
  that names the next page (`1/3`, `2/3`, `3/3`), then `abc` and OK. Every
  printable ASCII character stays reachable (WPA passwords). The digits stay
  together on the first page. The third page's free cell holds a space bar
  (user's call after review); the first two have none.
- Touch areas: each key's area covers half the gaps around it; the bottom row's
  area reaches the bottom of the screen (`reach`, as t-288/t-329). This adds
  one input to `Keyboard`: `reach`, the owner's margin below it.
- Wi-Fi in landscape: « Mot de passe incorrect » is not shown above the
  keyboard (it would leave 41 px keys); it stays on the network's row
  (user's call after review). Portrait unchanged.
- The field row (text, eye, ⌫), BOOT = OK, PWR = Retour, `ready`, `typed` /
  `erased` and the `Keyboard` interface stay as they are; the keyboard opens on
  a–m.

## Not in scope

Word prediction, AZERTY, sound or vibration on key press.

## For the builder

Exact page contents of the 3 symbol pages; the key height in landscape; a new
ADR (next free number) that records the switch from ADR-0049's 6/8-column
grid; `docs/design/README.md` section 6 and the theo-sim gallery page 4
updated; `ui_keyboard_tests.rs` covering halves, ⇧ across halves, symbol
cycling and the bottom row's touch area.
