# Interface i18n Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pick French or English on a first-boot welcome screen or in Settings, and draw the whole interface in that language.

**Architecture:** Every user-facing literal in `ui/` becomes `Tr.pick("fr", "en")` (one argument per language, so a missing translation is a compile error); `Tr` reads `Pod.language`, so a switch re-renders live. The `nvs` store leaves the network task for a settings owner (`src/device/settings.rs`) that both Wi-Fi and the language write through; it reads the language before the first frame and defers every write while playback or a job runs.

**Tech Stack:** Slint 1.18.1 (software renderer), `sequential-storage` 8, embassy, theo-sim (host simulator and UI tests, `i_slint_backend_testing`).

**Spec:** `docs/superpowers/specs/2026-12-19-interface-i18n-design.md`

## Global Constraints

- Work in the worktree `.claude/worktrees/t-415`, branch `t-415-feature/interface-i18n`, Oku task t-415 (one sub-task per plan task; `oku cli -a http://127.0.0.1:50051 task … --project theo-pod`).
- Read `docs/agents/host-build-and-worktrees.md` before the first host build; read `docs/design/README.md` before touching `ui/`.
- Paths are from the worktree root. "Host test" means `just test` (it runs the crates and theo-sim on the host target).
- Languages: `Language { fr, en }` in this order; list rows named `Français`, `English`.
- English: 24-hour clock `7:05`; long date `Tuesday 15 December`; next alarm `Tue 7:05`; tile `MON`; title `Monday`; unsynced clock `--:--`; quotes `“ ”`. French keeps `7h05`, `--h--`, `mardi 15 décembre`, `vendredi 1er janvier`, `mar 7h05`, `LUN`, `Lundi`, `« »` and its no-break spaces.
- A sentence with a value is a whole-sentence `Tr.pick` with the value concatenated inside each branch, never French fragments joined.
- Literals that stay outside `Tr`: hardware key names (`BOOT`, `PWR`), keyboard caps, font family names, `Charset`, import paths, `@image-url(...)` paths, literals with no letter (`" · "`, `":"`, `" %"`), and lines marked `// i18n-ignore` (language names, `Bonjour · Hello`).
- `ui/screens/ink_collect.slint` (developer feature) is not translated; the scanner skips it by name.
- No unbounded wait in the UI loop (ADR-0009); no flash write while `busy()`, re-checked right before the write (ADR-0051).
- Commits: Conventional Commits with `(t-415)`, no `Co-Authored-By`; the hook needs a trailer: `Review-waived: task commit; branch reviewed with /review before merge`. The merge commit carries `Reviewed-by:` after the final `/review`.
- Each task ends green on `just fmt`, `just check`, `just test`, `just lint`; firmware tasks also `just build`. Never flash.
- The handwriting branch (t-396, ADR-0057) adds UI strings and touches `src/main.rs`: whichever merges second converts the other's strings and rebases `main.rs`. ADR: the next free number at merge time (0058 today; recheck `git ls-tree --name-only origin/main docs/adr/`).

## Review Focus

1. **A stored code the firmware no longer knows** (downgrade, removed language): welcome screen, never a panic. Task 1 `store_language_unknown_code_is_none`. // Regression (t-415)
2. **A corrupt language record alone** must not erase the networks; a corrupt network record erases only its key. Task 1 `store_corrupt_language_keeps_networks`, `store_remove_networks_keeps_language`.
3. **An alarm ringing on the welcome screen** (pod updated from a French-only release with alarms set): the ringing screen covers it, BOOT stops it. Task 3 `ui_welcome_ring_covers_welcome`.
4. **A choice made during playback, then sleep or a network stop**: written once playback stops, or before sleep if idle; several choices → only the last; the same language twice → no write. Task 1 `pending_*` tests; Task 4 wiring.
5. **Long English strings** overflowing in portrait or landscape: Tasks 6–8 assert the rendered English text of each screen and review snapshots in both orientations.

---

### Task 1: Language record, network-only erase, pending write

**Files:**
- Create: `crates/theo-wifi/src/language.rs`, `crates/theo-wifi/src/language_tests.rs`, `crates/theo-wifi/src/pending.rs`, `crates/theo-wifi/src/pending_tests.rs`
- Modify: `crates/theo-wifi/src/lib.rs` (modules, re-exports), `crates/theo-wifi/src/store.rs`, `crates/theo-wifi/src/store_tests.rs`, `crates/theo-wifi/Cargo.toml` (description: "… and the pod's settings"), `crates/theo-wifi/ARCHITECTURE.md`

**Interfaces:**
- Produces:
  - `theo_wifi::Language { Fr, En }` (`Clone`, `Copy`, `Debug`, `PartialEq`, `Eq`), feature-free; `Language::code(self) -> u8` (`Fr` = 0, `En` = 1), `Language::from_code(u8) -> Option<Language>`.
  - In `store.rs`: `NETWORKS_KEY: u8 = 0` (renamed from `KEY`), `LANGUAGE_KEY: u8 = 1`, `LANGUAGE_VERSION: u8 = 1`; record bytes `[LANGUAGE_VERSION, code]`.
  - `Store::load_language(&mut self) -> Result<Option<Language>, StoreError>`: absent or unknown code → `Ok(None)`; bad version or length → `Err(Corrupt)`.
  - `Store::save_language(&mut self, Language) -> Result<(), StoreError>`.
  - `Store::remove_networks(&mut self) -> Result<(), StoreError>` (`remove_item` on `NETWORKS_KEY`).
  - `StoreError::Corrupt` display becomes "stored record is corrupt".
  - `theo_wifi::Pending<T: Copy + PartialEq>`: `new(stored: Option<T>)`, `choose(&mut self, value: T)` (no-op when equal to the stored value, replaces any pending one), `take(&mut self) -> Option<T>`, `written(&mut self, value: T)` (records it as stored), `restore(&mut self, value: T)` (puts back a value whose write was deferred, unless a newer choice is pending).

- [ ] **Step 1: Write the failing tests** (speculoos, helpers in `test_flash.rs`; each tagged `// Regression (t-415): …` where it pins a Review Focus line):
  - `language_codes_round_trip`, `language_unknown_code_is_none` (`from_code(2)`, `from_code(255)`).
  - `store_language_absent_is_none`; `store_language_survives_reboot` (save `En`, `into_flash`, new `Store` → `Some(En)`); `store_language_overwrite_keeps_last` (`Fr` then `En` → `En`).
  - `store_language_keeps_networks`, both orders.
  - `store_language_survives_page_migration`: save the language, then save network lists until the map has rotated past its first page (loop on the test flash's page count) → `Some(lang)` and the last list.
  - `store_language_unknown_code_is_none`: raw `[1, 9]` → `Ok(None)`.
  - `store_corrupt_language_bad_version`: raw `[7, 0]` → `Err(Corrupt)`, `load` still returns the list; `store_corrupt_language_bad_length`: raw `[1]` and `[1, 0, 0]` → same.
  - `store_map_corrupt_language_is_corrupt`: damaged map bytes (as the existing map-level `Corrupted` test does) → `load_language` is `Err(Corrupt)`.
  - `store_remove_networks_keeps_language`: networks and `Fr` stored; `remove_networks` → `load` empty, `Some(Fr)`.
  - `store_erase_clears_language`: `erase` → `Ok(None)`.
  - `pending_same_as_stored_is_skipped`, `pending_last_choice_wins`, `pending_take_empties`, `pending_restore_keeps_newer_choice`, `pending_written_then_same_choice_is_skipped`.
- [ ] **Step 2: Run** `just test`. Expected: FAIL (unresolved `Language`, `Pending`).
- [ ] **Step 3: Implement.** Reuse `self.buffer` and zeroize after each call as `load`/`save` do.
- [ ] **Step 4: Run** `just test`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(wifi): store the pod's language next to the networks (t-415)`.

### Task 2: Contract, `Tr` global and per-language formats

**Files:**
- Create: `ui/tr.slint`, `tools/theo-sim/src/ui_tr_tests.rs`
- Modify: `ui/pod.slint`, `ui/main.slint` (export `Tr`, `Language`), `ui/screens/common.slint`, `ui/screens/alarm.slint`, `alarm-day.slint`, `alarm-period.slint`, `alarm-ring.slint`, `notice.slint`, `tools/theo-sim/ui/sim.slint` (exports), `tools/theo-sim/src/bind.rs`, `tools/theo-sim/src/lib.rs` (module list), and the sim tests that call the moved helpers: `ui_clock_tests.rs`, `ui_wake_rows_tests.rs`, `ui_states_tests.rs`

**Interfaces:**
- Produces in `ui/pod.slint`: `export enum Language { fr, en }`; in `Pod`: `in-out property <Language> language: Language.fr;`, `in property <bool> language-chosen: true;`, `callback choose-language(Language);`.
- Produces in `ui/tr.slint`, `export global Tr`, all `public pure function`, reading `Pod.language`:
  - `pick(fr: string, en: string) -> string`
  - `plural(n: int, fr-one: string, fr-other: string, en-one: string, en-other: string) -> string` (form only; French "one" for 0 and 1, English for 1)
  - `weekday(day: int)` (0 = Monday) `lundi`/`Monday`; `weekday-short(day)` `lun`/`Mon`; `weekday-tile(day)` `LUN`/`MON`; `weekday-title(day)` `Lundi`/`Monday`
  - `month(month: int)` (1 = January), `month-short(month)` (French as today: `jan`, `fév`, `mar`…; English `Jan`, `Feb`…)
  - `time(minute: int)` `7h05`/`7:05`; `status-clock(synced: bool, minute: int)` `--h--`/`--:--` when unsynced, empty out of 0..=1439
  - `next-alarm(day: int, minute: int)` `mar 7h05`/`Tue 7:05`
  - `date(day-since-epoch: int)`: `mardi 15 décembre`, `vendredi 1er janvier` / `Tuesday 15 December`; empty for -1
- `Format.civil`, `Format.weekday`, `Format.two-digits` stay in `common.slint` (language-free). `Format.time`, `Format.alarm`, `Format.status-clock` and the `DayName` global are deleted; callers use `Tr`. `sim.slint` exports `Tr` instead of `DayName`.
- Simulator: `bind.rs` handles `choose-language` (intent logged `choose-language en`/`fr`, kept in memory); `Ui::set_language(Language)` for tests.

- [ ] **Step 1: Write the failing tests** in `ui_tr_tests.rs` (`ui.global::<Tr>().invoke_…` after `set_language`):
  - `tr_pick_follows_the_language`: `pick("Annuler", "Cancel")` → `Annuler`, then `Cancel`.
  - `tr_plural_french_zero_is_singular`, `tr_plural_english_zero_is_plural`.
  - `tr_time_formats`: 425 → `7h05`/`7:05`; 0 → `0h00`/`0:00`.
  - `tr_status_clock_formats`: unsynced → `--h--`/`--:--`; 1440 → empty.
  - `tr_next_alarm_formats`: (1, 425) → `mar 7h05`/`Tue 7:05`.
  - `tr_date_formats`: 2026-12-15 → `mardi 15 décembre`/`Tuesday 15 December`; 2027-01-01 → `vendredi 1er janvier`/`Friday 1 January`; -1 → empty.
  - `tr_every_index_is_named`: days 0–6 (four day forms) and months 1–12 (two forms), both languages, non-empty.
- [ ] **Step 2: Run** `just test`. Expected: FAIL (no `Tr`).
- [ ] **Step 3: Implement** the contract, `tr.slint`, the moves, the sim exports and binding; port the three sim test files to `Tr`.
- [ ] **Step 4: Run** `just test`, `just check`, `just build`. Expected: PASS; French assertions unchanged.
- [ ] **Step 5: Commit** `feat(ui): pick strings and formats by language (t-415)`.

### Task 3: Welcome and Language screens, Settings row

**Files:**
- Create: `ui/screens/language.slint`, `tools/theo-sim/src/ui_language_tests.rs`
- Modify: `ui/main.slint`, `ui/screens/settings.slint`, `tools/ui-icons/generate.py` + regenerated `ui/icons/`, `ui/icons.slint` (`just ui-icons`), `tools/theo-sim/src/main.rs` (start option), `tools/theo-sim/src/lib.rs`

**Interfaces:**
- Consumes: Task 2's `Language`, `Pod.language`, `Pod.language-chosen`, `Pod.choose-language`, `Tr`.
- Produces: `export component LanguageList` with `in property <bool> welcome;`, `in property <bool> wide;`, `callback back();`, `callback chosen();`, `public function activate()` (BOOT: picks the focused row); element ids `LanguageList::fr-row`, `LanguageList::en-row`, `Settings::language`; icon `Icons.globe` (same sizes as `wifi`).
- Routing in `main.slint`:
  - `Screen` gains `welcome`, `language`; `property <Screen> screen: Pod.language-chosen ? Screen.library : Screen.welcome;` (a binding, so the firmware's value set after `MainWindow::new` applies).
  - `boot()`: an explicit `welcome`/`language` branch calling `language-list.activate()`, before the final `player.activate()` fallback; the ringing branch stays first.
  - `pwr()`: explicit branches — `welcome` does nothing, `language` → Settings; neither falls through to `player-from`.
  - A row sets `Pod.language`, calls `Pod.choose-language(l)`, then `chosen()`: welcome → Library; Settings → stays, the current language marked with `Icons.check`. Focus starts on the current language's row.
- Welcome: header `Bonjour · Hello` (`// i18n-ignore`), no back. Language screen: header and Settings row label `Tr.pick("Langue", "Language")`, back and PWR → Settings. Settings row first, icon globe.
- Simulator: env `THEO_SIM_WELCOME=1` starts with `language-chosen = false`; default `true` and French.

- [ ] **Step 1: Write the failing tests** (portrait and landscape as `ui_settings_tests.rs` does):
  - `ui_welcome_shown_when_no_language`: `en-row` present, `Library::settings-button` absent.
  - `ui_welcome_pick_english_opens_library`: tap `en-row` → calls `["choose-language en"]`, `Pod.language == en`, Library shown with English text (assert one rendered label, e.g. the settings button's accessible text).
  - `ui_welcome_boot_picks_focused_row`: BOOT → `choose-language fr`, Library shown.
  - `ui_welcome_pwr_does_nothing`: PWR → no call, still welcome.
  - `ui_settings_language_opens_the_list`: Settings → tap `Settings::language` → list; PWR → Settings.
  - `ui_settings_language_switch_is_live`: tap `en-row` → `choose-language en`, still on the list, header text `Language`, check mark on `en-row`; tap `fr-row` → header `Langue`, check on `fr-row`.
  - `ui_welcome_ring_covers_welcome` (`// Regression (t-415)`): `language-chosen = false`, ringing → the ringing element is on top; BOOT stops the ring and the welcome screen remains.
- [ ] **Step 2: Run** `just test`. Expected: FAIL.
- [ ] **Step 3: Implement** the screen, routing, row, globe icon (circle, equator and meridian ellipse in `generate.py`'s style), sim option.
- [ ] **Step 4: Run** `just test`; check `just sim` and `THEO_SIM_WELCOME=1 just sim` in both orientations and languages. Expected: PASS, layouts fit.
- [ ] **Step 5: Commit** `feat(ui): choose the language at first boot and in Settings (t-415)`.

### Task 4: Settings owner in the firmware

**Files:**
- Create: `src/device/settings.rs` (replaces `src/device/wifi_store.rs`, deleted)
- Modify: `src/device/mod.rs`, `src/device/network.rs`, `src/device/network/wifi.rs`, `src/device/storage.rs`, `src/podcasts.rs`, `src/main.rs`, `src/pod.rs`

**Interfaces:**
- Consumes: Task 1's `Store` methods, `Language`, `Pending`; Task 2's contract.
- Produces in `settings.rs` (the only owner of the `nvs` store):
  - `static STORE: embassy_sync::mutex::Mutex<CriticalSectionRawMutex, Option<Region>>` and `static PENDING: blocking_mutex::Mutex<CriticalSectionRawMutex, RefCell<Pending<Language>>>`; `Region` as today, plus the language and `remove_networks` calls. If `Region` is not `Send`, stop and report: the owner then has to live in one task with request signals.
  - `pub async fn open(flash: FLASH<'static>) -> Option<Language>`: binds the partition (as `wifi_store::open`), loads the language (`Corrupt`/`Flash` logged → `None`, never erases), seeds `PENDING`, stores the region in `STORE`.
  - `pub fn busy() -> bool`: moved from `wifi.rs` (keeps its `audio-bench` gating).
  - `pub async fn load_networks() -> Option<KnownNetworks>`: `None` without a store; a corrupt network record → `remove_networks`, and only if that fails `erase` (logged); a flash fault → empty.
  - `pub enum SaveError { Busy, Failed, NoStore }`; `pub async fn save_networks(&KnownNetworks) -> Result<(), SaveError>`: under the lock, `busy()` re-checked just before writing.
  - `pub fn choose_language(language: Language)`: `Pending::choose`, then wakes the task through a `Signal<CriticalSectionRawMutex, ()>`.
  - `#[embassy_executor::task] async fn run()`, spawned from `main`: `select(WAKE.wait(), Ticker 5 s)`; on each turn `write_pending().await`.
  - `async fn write_pending()`: `take()`; lock `STORE`; if `busy()` (re-checked after the lock) → `restore`; else write, `written` on success, log on failure (not retried).
  - `pub async fn flush_before_sleep()`: `write_pending()` once; called by `storage::flush_before_sleep` inside its existing `SLEEP_FLUSH_TIMEOUT` bound (keep its const assertion true; adjust only if the bound no longer covers it, and say so).
- Radio (`wifi.rs`): the `store` field and parameter go; `serve` loads with `settings::load_networks()`; `Action::Save` calls `settings::save_networks` and maps `Busy` → `SaveDeferred` (as today), `Failed`/`NoStore` → `SaveFailed`; `Session::new(known, has_store)`.
- `network::start(spawner, wifi)` (no flash); `run`/`serve` lose the store and the t-133 borrow comment; `podcasts::spawn` loses the flash argument.
- `pod::bind(ui, language: Option<Language>)`: exhaustive `match` both ways between `theo_wifi::Language` and the Slint `Language` (no `_` arm); sets `Pod.language` (`Fr` for `None`), `language-chosen = language.is_some()`; `on_choose_language` → `settings::choose_language`. Under `audio-bench`, `main` does not bind and still spawns the owner.
- Boot order in `main`: `let language = settings::open(board.flash).await;` → spawn `settings::run` → `podcasts::spawn(…)` → `MainWindow::new()` → `pod::bind(&ui, language)`. One flash read before the first frame; no wait in the UI loop.

- [ ] **Step 1: Implement** the above (firmware `src/` has no host tests; behaviour is covered by Task 1's `Store`/`Pending` tests and Task 3's UI tests).
- [ ] **Step 2: Run** `just check`, `just lint`, `just build`, `just frame-check`. Compare `just build` flash/RAM sizes and the network future's size with the last `main` build (`b033a2c`); report both. Expected: all pass, frame-check within bounds, the radio future no larger.
- [ ] **Step 3: Commit** `feat(pod): keep the chosen language across reboots (t-415)`.

### Task 5: String check

**Files:**
- Create: `tools/theo-sim/src/ui_strings.rs`, `tools/theo-sim/src/ui_strings_tests.rs`
- Modify: `tools/theo-sim/src/lib.rs`

**Interfaces:**
- Produces: `ui_strings::violations(file: &str, source: &str) -> Vec<Violation>`; `ui_strings::scan(dir: &Path) -> Result<Vec<(PathBuf, Violation)>, ScanError>` (Snafu; `Io`, `ContractMissing` when `pod.slint` was not visited, so a wrong path fails loudly); `Violation { line: usize, literal: String, kind: ViolationKind }`, `ViolationKind { Untranslated, EmptyTranslation, Unterminated }`.
- Rules: walk with `char_indices` (UTF-8 safe); skip `//` and `/* */` comments; a literal with a letter is a violation unless inside the parentheses of `Tr.pick(`/`Tr.plural(` at any nesting (parentheses inside literals don't count), in an `import` line, inside `@image-url(`, the value of `font-family:`, inside `component Charset`, on a line ending `// i18n-ignore`, inside `ui/tr.slint`'s day and month tables (the file is skipped), `"BOOT"`/`"PWR"`, or a single-character literal in `keyboard.slint`/`key_cap.slint`. In a template `"a \{expr} b"` only the text parts count. `ink_collect.slint` is skipped. `""` as a direct `Tr.pick`/`Tr.plural` argument is `EmptyTranslation`; a literal still open at end of input is `Unterminated`.

- [ ] **Step 1: Write the failing tests**, inline Slint snippets:
  - `strings_bare_text_is_untranslated`: `text: "Annuler";` → one `Untranslated`, line 1.
  - `strings_pick_arguments_pass`: `Tr.pick("reste " + m, m + " left")` → none; `strings_paren_inside_literal_passes`: `Tr.pick("a (b", "c) d")` → none.
  - `strings_empty_translation_flagged`.
  - `strings_comments_and_imports_pass`; `strings_image_url_passes`: `@image-url("icons/wifi.svg")` → none.
  - `strings_template_text_is_checked`: `"\{n} min"` → `Untranslated`; `"\{n}"` → none.
  - `strings_letterless_literals_pass`, `strings_allowlist_passes` (`font-family`, `BOOT`), `strings_ignore_marker_passes` (`text: "Français"; // i18n-ignore`).
  - `strings_escaped_quote_inside_literal`, `strings_non_ascii_literal_located` (`"Année"` on line 3 → line 3), `strings_unterminated_literal_reported`.
  - `strings_scan_without_contract_fails`: an empty temp dir → `Err(ContractMissing)`.
- [ ] **Step 2: Run** `just test`. Expected: FAIL.
- [ ] **Step 3: Implement** a hand-written scanner (no new dependency).
- [ ] **Step 4: Run** `just test`. Expected: PASS.
- [ ] **Step 5: Commit** `test(ui): find untranslated interface strings (t-415)`.

### Task 6: Convert the library and playback screens

**Files:** `ui/screens/library.slint`, `lookup.slint`, `periods.slint`, `episodes.slint`, `episode-row.slint`, `player.slint`, `mini-player.slint`, `unfollow.slint`, `erase.slint`, `notice.slint`, the rest of `common.slint` (`Format.minutes`, `episode-meta`, `length`…); test `tools/theo-sim/src/ui_english_library_tests.rs`. Steps: shared conversion steps below.

### Task 7: Convert the alarm screens

**Files:** `ui/screens/alarm.slint`, `alarm-day.slint`, `alarm-period.slint`, `alarm-playlist.slint`, `alarm-ring.slint`; test `tools/theo-sim/src/ui_english_alarm_tests.rs`. Steps: shared conversion steps below.

### Task 8: Convert the settings screens and components

**Files:** `ui/screens/settings.slint`, `wifi.slint`, `ui/components/*.slint`, `ui/main.slint`; test `tools/theo-sim/src/ui_english_settings_tests.rs`. Steps: shared conversion steps below.

#### Shared conversion steps (Tasks 6–8)

Wrap every user-facing literal of the task's files in `Tr.pick`/`Tr.plural` with the English text (natural short UI English, written by the implementer), then verify.

**Interfaces:** Consumes Task 2's `Tr` and Task 5's `violations`/`scan`.

- [ ] **Step 1: Write the failing tests** in the task's `ui_english_*_tests.rs`: for each screen of the group, set English, open it (portrait and landscape), and assert two or three of its rendered labels equal the English text; for each plural on those screens, assert n = 0, 1, 2 in both languages (e.g. episode counts, minutes). Run `just test`: FAIL.
- [ ] **Step 2: Convert** the group. Sentences with values become whole-sentence picks; plurals use `Tr.plural`. Keep French `« »`, `“ ”` in English, and no-break spaces exactly as today.
- [ ] **Step 3: Run** `violations` over the group's files (a throwaway `-- --nocapture` test). Expected: 0.
- [ ] **Step 4: Run** `just test`, `just check`, `just build`. Expected: PASS, French tests unchanged.
- [ ] **Step 5: Review** each screen's English snapshot in both orientations (`snapshot::save` from the new tests into the scratchpad when `THEO_SIM_SNAPSHOT_DIR` is set); fix overflow by shorter wording (elide only where the French already elides). Attach the snapshots to the task report (not committed).
- [ ] **Step 6: Commit** `feat(ui): translate the <group> screens (t-415)`.

### Task 9: Gate and documentation

**Files:**
- Modify: `tools/theo-sim/src/ui_strings_tests.rs`, `AGENTS.md`, `ui/text.slint` (header), `docs/design/README.md` (Langue screen and welcome entries), `docs/adr/README.md`
- Create: `docs/adr/<next>-translate-the-interface-in-slint.md`

- [ ] **Step 1: Write the test** `strings_ui_tree_is_fully_translated`: `scan(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui"))` is `Ok` and empty. `just test` already runs theo-sim: no new `just` recipe.
- [ ] **Step 2: Check the glyphs**: build, and confirm the embedded fonts cover `“ ” « »` and the no-break spaces used in the English and French strings (render one test string of each in the sim snapshot). Expected: no tofu.
- [ ] **Step 3: Run** `just test`. Expected: PASS; if not, convert what it lists.
- [ ] **Step 4: Write** the ADR (Slint-side `Tr.pick`, why not `@tr`/Fluent, the settings owner taking the `nvs` store from the network task, network-only erase, welcome screen; amends ADR-0034 and ADR-0051); index it. `AGENTS.md` rule: "Every user-facing string in `ui/` goes through `Tr` with every language; write the translations in the same change (`just test` checks)." Update the `text.slint` header and the design README.
- [ ] **Step 5: Run** `just fmt`, `check`, `test`, `lint`, `build`. Expected: all pass.
- [ ] **Step 6: Commit** `docs(ui): record the interface translation (t-415)`.

## Deferred (not in this plan)

- `Tr.pick` evaluates both branches on hot bindings (measure before optimising).
- A lint that flags identical French and English arguments.
- A pod without an `nvs` partition shows the welcome screen on every boot.
- Flash reads during audio (the boot read happens before playback can start).
