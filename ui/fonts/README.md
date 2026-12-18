# Embedded fonts

Static instances cut from the Google Fonts variable fonts with fonttools
4.55.3 (`fonttools varLib.instancer`), OFL 1.1 (licences alongside).

| File | Source | Axes |
| --- | --- | --- |
| `Nunito-Medium.ttf` | `ofl/nunito/Nunito[wght].ttf` | wght=500 |
| `Nunito-SemiBold.ttf` | `ofl/nunito/Nunito[wght].ttf` | wght=600 |
| `Fredoka-Medium.ttf` | `ofl/fredoka/Fredoka[wdth,wght].ttf` | wdth=100, wght=500 |

Sources from `https://github.com/google/fonts` (`main`), SHA-256:

- `Nunito[wght].ttf`: `bb55a5ca5c2042335b3991af27c4d0705d0ef41cac6164ac737fd8f2a1e85207`
- `Fredoka[wdth,wght].ttf`: `2ba02e68b152868aef9ba28e24b3648c7d457fe6f25c761f2c2c53fb61a73fc8`

Committed files, SHA-256 (a rebuilt or swapped file shows up here):

- `Nunito-Medium.ttf`: `e76541d4b025d20b1c7d2c535316c3481626dfb2e9e6287c6c05a4b5c266e6c9`
- `Nunito-SemiBold.ttf`: `7f4bb1f62164519bb2fb27bed418fd068b84ff715344b4d1422a5fdefc3be37f`
- `Fredoka-Medium.ttf`: `b22be124391dad2cfec8b986febbd9bf3a908ff9efc57c61066bf5bee1933a0b`

Licences: the OFL texts are `Nunito-LICENSE.txt` and `Fredoka-LICENSE.txt`;
they ship with every firmware build distributed from this repository. The
review is manual: `cargo deny` sees only Rust crates.

Neither font has "→" (U+2192): use the arrow icons.

The two Nunito files also map "●" (U+25CF) to their bullet glyph (t-390,
fonttools 4.55.3, cmap only): Slint draws a masked `TextInput` with that
fixed character, which neither font had.
