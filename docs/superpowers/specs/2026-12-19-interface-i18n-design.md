# Interface i18n: design

- Date: 2026-12-19
- Task: t-415
- Status: draft, pending approval

## Intent

The interface is French only: every user-facing string is a literal in
`ui/screens/*.slint` and `ui/components/*.slint`, and the date and time
formats (`ui/screens/common.slint`, `ui/screens/alarm.slint`) are French.
The project is to be shared more widely, so a pod flashed from a GitHub
release (ADR-0013) must be usable by someone who does not read French.

No human translates. An AI writes every language's text during
development, in the same change that adds or edits a string.

## Goals

- One firmware image holds every language; the user picks one.
- **Welcome screen at first boot**: while no language is stored, the pod
  opens on a language list instead of the Accueil (home screen, t-428).
  Picking one applies it and continues to the Accueil.
- **Settings › Language**: the same list, reachable at any time, with a
  back action. The change applies immediately, without a restart.
- The choice survives reboots and card swaps (stored in the internal
  flash, not on the SD card).
- Launch languages: French and English.
- Everything the interface draws itself is translated: labels, buttons,
  headers, notices, day and month names, the time format, plurals,
  punctuation (French spaces before `?` `:` and `« »`; English `“ ”`).
- A string missing in any language fails the build.

## Non-goals

- Non-Latin scripts (Cyrillic, Greek, CJK) and right-to-left text. The
  current fonts (Nunito, Fredoka) only cover Latin alphabets.
- Feed content: show and episode titles stay as published.
- Text input: the `a`–`z` keyboard (ADR-0056) and handwriting (ADR-0057)
  are language-neutral and stay unchanged.
- A human translation workflow (`.po`, Weblate, Fluent).
- Detecting the language automatically.
- Log and error strings in Rust (developer-facing, English).

## Anti-goals

- A screen showing an empty or untranslated string in any language.
- An unbounded wait or a flash write stalling the UI loop or audio
  (ADR-0009; ADR-0051's deferred writes).
- A set-up pod falling back to the welcome screen in normal use.

## Constraints

- `no_std` firmware, Slint software renderer. It embeds glyphs for the
  characters of `.slint` string literals at each literal `font-size`
  (`ui/text.slint`), so translations written as literals are embedded
  with no `Charset` change for Latin languages.
- `ui/pod.slint` is the UI ↔ firmware contract (ADR-0034); the simulator
  (`tools/theo-sim`, `just sim`) implements it too.
- Persistent settings that must exist before the SD card live in the
  `data/nvs` partition through `sequential-storage` (ADR-0051,
  `crates/theo-wifi/src/store.rs`, key `0` = known networks). Writing
  flash parks the second core, which decodes audio.
- Oku's guideline says "i18n via Fluent"; it does not fit here
  (`fluent-bundle` needs `std`). The ADR records the deviation.

## Approaches

- **A. Slint `@tr` with bundled `.po` files** (also considered with an id
  per string). Standard gettext tooling and real plural rules, but the
  screens show ids or source strings that can drift, a missing id is not
  a compile error, and glyphs present only in `.po` files may not be
  embedded by the software renderer (unverified; would need a spike and a
  `Charset` check). Its main advantage, a format human translators know,
  is moot: nobody translates by hand.
- **B. Rust supplies every string** (Fluent or tables). Hundreds of new
  contract properties, the simulator must fill them; no gain over C.
- **C. Translation in Slint itself (chosen).** Every string is written as
  a call that takes one literal per language, e.g.
  `Tr.pick("Paramètres", "Settings")`. Picked by the user because the
  compiler enforces that every language is present, glyphs are embedded
  for free, screens stay readable with all languages side by side, and
  the switch is live in the device, simulator and live preview. Cost:
  adding a language adds one argument to every call (an AI pass, checked
  by the compiler); plural rules are hand-written, which suffices for
  Latin languages.

## Design

### Contract (`ui/pod.slint`)

- `export enum Language { fr, en }`; order is the list order on screen.
- In `Pod`: `in-out property <Language> language` and
  `in property <bool> language-chosen` (false → welcome screen), plus
  `callback choose-language(Language)`. The UI sets `language` at once for
  a live switch and calls `choose-language` so the firmware stores it.

### `Tr` global (new `ui/tr.slint`)

- `pick(fr, en) -> string`: returns the argument of `Pod.language`. One
  parameter per language, so a missing translation is an arity error.
- `plural(n, fr-one, fr-other, en-one, en-other)`: French "one" covers 0
  and 1, English "one" only 1. How the count is inserted is the
  builder's call.
- The formatting helpers move here, per language: weekday and month
  names (long and short), the time of day, the next-alarm line
  (`mar 7h05`), the long date (`mardi 15 décembre`, `vendredi 1er
  janvier`).
- Every user-facing literal in `ui/` goes through `Tr`. Exceptions stay
  literal: hardware key names (`BOOT`, `PWR`), keyboard caps, font
  family names, `Charset`.

### Screens

- **Welcome** (new): no header back action; a short greeting in both
  languages, then one row per language, named in its own language
  (`Français`, `English`). Picking one sets the language, calls
  `choose-language`, and shows the Accueil. BOOT/PWR navigation follows
  ADR-0039; the status bar's house is hidden on it. Portrait and landscape like every screen.
- **Settings**: a new `Langue` / `Language` row, first in the list, with a
  globe icon (new icon via `tools/ui-icons`) so it can be found without
  reading it. It opens the same list with a back action.
- Sketch (portrait):

  ```
  ┌──────────────────────┐
  │  Bonjour · Hello     │
  │                      │
  │  ┌────────────────┐  │
  │  │ Français       │  │
  │  └────────────────┘  │
  │  ┌────────────────┐  │
  │  │ English        │  │
  │  └────────────────┘  │
  └──────────────────────┘
  ```

### Firmware

- The `nvs` store gets its own owner, independent of the radio (user
  decision, 2026-12-19): `src/device/settings.rs` holds the store and
  defers every write while playback or a job runs. The Wi-Fi task no
  longer owns the store; its saves go through the owner like the
  language's. Stopping or a failure of the network task never loses a
  pending language write.
- The language is stored under a new key in the same map as the Wi-Fi
  networks; a version byte and the language code.
- Read at boot before the first frame: found → `language` set,
  `language-chosen = true`; absent, unknown code or unreadable →
  `language-chosen = false` (welcome screen).
- Written when `choose-language` fires, unless unchanged; while playback
  or a job runs the write waits (last choice wins), re-checked right
  before writing. Before deep sleep the owner writes a pending choice if
  nothing is playing. A power cut before the write means the welcome
  screen once more: acceptable.
- A corrupt network record erases only the network key; a corrupt
  language record is ignored (welcome screen). Only a map too damaged to
  remove one key erases the whole partition.
- Simulator: keeps the language in memory and can start in either state
  (language chosen or welcome).

### Documentation and rules

- New ADR (next free number) for the Slint-side translation, the stored
  language and the Fluent deviation; amends ADR-0034 and ADR-0051.
- `AGENTS.md`: every user-facing string goes through `Tr` with all
  languages; an AI writes the translations in the same change.
- `ui/text.slint` header and `docs/design/README.md` updated.

## My calls (correct any)

- Launch languages French and English; default before a choice is
  irrelevant since the welcome screen shows both.
- Sentences with a number or a value are whole-sentence picks per
  language (the value inlined in each branch), never French fragments
  concatenated: English word order differs and Slint has no format
  strings.
- No Rust code sets user-facing text today (checked: only the
  language-neutral `ink-progress`), so the contract needs no enum-for-
  string change. The `ink-collect` screens are a developer feature
  (`ink-collect` Cargo feature, excluded from releases) and stay
  untranslated.
- A `just` check (run by `just lint`) fails on a user-facing string
  literal in `ui/` outside `Tr` and on an empty translation. Its
  allowlist: hardware key names, keyboard caps, font family names,
  `Charset`.
- `Tr.pick` and friends are pure functions reading `Pod.language`, so
  every binding re-evaluates on a switch; no result is cached in an init
  callback.
- The ringing-alarm screen keeps its priority over the welcome screen, as
  over every screen today. A pod updated from a French-only release has no
  stored language, so it shows the welcome screen once.
- A deferred language write waits for playback and jobs to end, then is
  written, exactly like a deferred Wi-Fi save, with no time limit.
- The simulator starts with `language-chosen = true` and French, so the
  existing simulator tests keep their French assertions; an option starts
  it on the welcome screen. New tests cover the English switch.
- English uses the 24-hour clock (`7:05`, the alarm and status bar), and
  day-month order (`Tuesday 15 December`).
- Language stored in the existing `nvs` partition, next to Wi-Fi, through
  a settings owner shared with Wi-Fi.
- Welcome screen leads to the Accueil, not to Wi-Fi setup.
- `Language` row first in Settings.
- Design screenshots in `docs/design/screens/` stay French.

## Left to the builder

- `Tr` function names and the plural mechanics.
- How the existing literals are converted (one pass or per screen) and
  how long English strings are fitted (elide, wording).
- Verification: each screen in both languages and orientations in
  `just sim`, plus `just check`, `test`, `lint`, `build`.
