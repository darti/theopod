# ADR-0061: Translate the interface in Slint

- Status: Accepted; board check pending
- Date: 2026-12-19
- Related: t-415; amends ADR-0034 (UI contract) and ADR-0051 (store
  owner); ADR-0025 (allocator), ADR-0060 (rare screens, link reach),
  ADR-0039 (buttons), ADR-0007 (regression tests)
- Spec: `docs/superpowers/specs/2026-12-19-interface-i18n-design.md`

## Context

The interface was French only, written as literals in `ui/`. The pod
must also speak English, switchable at run time without a restart, and a
first boot must ask which language to use.

Constraints:
- The software renderer embeds, per literal `font-size`, only the glyphs
  of the `.slint` string literals (`ui/text.slint`); a glyph absent from
  every literal is drawn blank.
- `ui/pod.slint` is the UI ↔ firmware contract and the simulator
  implements it (ADR-0034).
- The language must be read before the first frame, so before the SD
  card: the only early store is the `nvs` partition, until now owned by
  the network task for the Wi-Fi networks (ADR-0051).
- Oku's guideline says "i18n via Fluent"; `fluent-bundle` needs `std`.
- Nobody translates by hand: an AI writes every language in the change
  that adds a string.

## Decision

- **Translation in Slint.** Every user-facing string is a call with one
  literal per language in `ui/tr.slint`'s `Tr` global:
  `Tr.pick("Paramètres", "Settings")`, `Tr.plural(n, fr-one, fr-other,
  en-one, en-other)` (French "one" is 0 and 1, English 1 only), and the
  per-language formats (weekday and month names, `7h05` / `7:05`, the
  next alarm, the long and short date). `Tr` reads `Pod.language`, so a
  switch is live on the device, in `just sim` and in the live preview.
  - A missing language is an arity error from the compiler.
  - Every translation is a literal, so its glyphs are embedded with no
    `Charset` change. Checked: the three faces hold « » “ ” U+00A0,
    U+202F and every other non-ASCII character of `ui/` literals (`→`,
    U+2192, absent from every face, is drawn blank in a sim snapshot).
  - A sentence with a value is one `pick`, the value inside each branch,
    never French fragments joined.
  - Exceptions stay literal: `BOOT`, `PWR`, keyboard caps, font family
    names, `Charset`, letterless strings, lines marked `// i18n-ignore`
    (the welcome's "Bonjour · Hello", the language names).
- **The gate.** `tools/theo-sim/src/ui_strings.rs` scans every `.slint`
  file under `ui/` (except `tr.slint` and the ink tool) for
  a literal with a letter outside a `Tr` call, or an empty translation;
  `strings_ui_tree_is_fully_translated` fails `just test` and lists them.
  `AGENTS.md` makes it a rule.
- **Screen copy as pure functions.** The Slint testing backend has no
  accessible label for a software-renderer embed (below), so each screen
  exports a `<Screen>Copy` global the UI tests read. Its members are
  `pure function`s where possible: a global property with a binding adds
  initialisation code to `InnerMainWindow::new`, a function does not.
- **Contract.** `Pod` gains `enum Language { fr, en }` (list order),
  `in-out property language`, `in property language-chosen` (default
  true) and `callback choose-language(Language)`. The UI sets `language`
  at once and asks the backend to store it.
- **Welcome screen.** `screen` is bound to `Pod.language-chosen ?
  Screen.home : Screen.welcome`: a pod without a stored language (first
  boot, or upgraded from a French-only firmware) opens on « Bonjour ·
  Hello », one row per language named in its own language, no back, PWR
  does nothing, the status bar's house hidden. A choice opens the
  Accueil. The ringing alarm covers it like any screen; stopping it keeps
  the welcome (no Lecture) so the binding survives. Paramètres gains a
  first row, Langue, opening the same list with a back and a check.
- **A settings owner takes the store.** `src/device/settings.rs` is the
  only owner of the `nvs` store (it replaces `wifi_store.rs`); the
  network task loads and saves its networks through it. Key 0 holds the
  networks (ADR-0051), key 1 the language: `[LANGUAGE_VERSION, code]`
  (`crates/theo-wifi/src/store.rs`).
  - Read once at start, before the first frame. Absent, unknown or
    unreadable: `language-chosen = false`.
  - `choose_language` never blocks; the owner's task writes the last
    choice when the flash is free (no playback, no job), rechecked under
    the lock, retried 5 s after a deferral (t-441). A stopped or failed network task loses
    nothing.
  - Before deep sleep, `flush_before_sleep` asks the task to write a
    pending choice within a 400 ms budget, not yet measured on the
    board (exception below, ADR-0051).
- **Network-only erase.** A corrupt network record removes key 0 only;
  the whole partition is erased only if that removal fails (then the
  language is asked again). A corrupt language record is ignored: the
  welcome shows.
- **Link reach (scoped exception to ADR-0025's allocator choice).** The
  translation made `InnerMainWindow::new` too large for its literal pool:
  the farthest `L32R` missed by 4,424 B. The global allocator is now
  `OutlinedHeap` (`src/device/mod.rs`), forwarding to `esp_alloc::HEAP`
  through `#[inline(never)]` methods, with `esp-alloc`
  `default-features = false, features = ["esp32s3", "compat"]`; the
  allocator's inlined body no longer repeats at each of `new`'s
  allocations. Margin: −4,424 B → 40,476 B, then 75,760 B after ADR-0060
  on `main` (measured as in ADR-0060: `objcopy -R .xt.prop -R .xt.lit`,
  worst `((pc+3)&~3) - target` against 262,144 B). Nothing else changes
  ADR-0025.

## Rejected

- **Slint `@tr` with bundled `.po` files.** Gettext tooling and real
  plural rules, but screens hold ids or source strings that drift, a
  missing translation is not a compile error, and glyphs present only in
  `.po` files may not be embedded by the software renderer. Its main
  advantage, a format translators know, is moot.
- **Fluent, or Rust tables feeding every string.** `fluent-bundle` needs
  `std`; either way hundreds of new contract properties that the
  simulator must fill, for no gain. A deviation from Oku's "i18n via
  Fluent" guideline, recorded here.
- **The network task keeps the store and writes the language.** A
  stopped or failed network task would lose a pending choice, and the
  language would depend on the radio's lifecycle.

## Consequences

- Adding a language adds one argument to every `Tr` call and every
  helper (an AI pass, checked by the compiler) and a `Language` variant;
  plural rules are hand-written, enough for Latin languages.
- `Tr.pick` evaluates both literals on a binding; not measured as a cost.
- Accepted test gap: Slint 1.18.1 forces `accessibility = false` for the
  software-renderer embed (`i-slint-compiler` `lib.rs` 341-345), so UI
  tests assert the `<Screen>Copy` globals, and the scanner catches
  literals. A screen bound to the wrong `Copy` member goes undetected;
  the snapshots in both languages are the check.
- A missing glyph renders blank, not as a box: a new script or symbol in
  a translation needs a snapshot look, or a `Charset` entry if it comes
  from runtime data.
- A power cut before the write, or a choice left pending at sleep by a
  job (logged as a warning), means the welcome screen once more.
- A failed language write is logged and dropped, not retried: the
  previous language, or the welcome screen, comes back at the next boot.
- A pod without an `nvs` partition shows the welcome screen at every
  boot.
- The network task's frame margin is 1,892 B after the merge with
  `main`; watch it before more network work.
- At sleep, playback does not defer the language write, only a job does,
  so the last moments of audio may stall. This overrides the spec's "if
  nothing is playing" so that a choice is not lost at sleep.
- Amended (t-441): `device::flash_busy` holds the catalogue-job flag and
  the busy predicate (playback or a job). `settings` and the radio read
  it, and the job sets it, so `settings` no longer reads `network`. The
  language retry runs only while a write is deferred, so an idle pod does
  not wake every 5 s.
- `Language` and `Pending` live in `theo-wifi` because the `nvs` store
  does, until a second setting justifies a settings crate.
- `language-chosen` is true by default in the UI, but the firmware passes
  false without a usable store, so such a pod asks on every boot.
