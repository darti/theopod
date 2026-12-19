# Podcast search and follow Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Task:** parent: t-343 (one Oku sub-task per plan task)

**Goal:** Paramètres › « Ajouter une émission » searches `rss-rf.aerion.me` by name and follows the show tapped.

**Architecture:** A HAL-independent `theo_podcasts::search` module builds the query URL, parses the JSON answer and holds the screen's view logic (shared with theo-sim). The network task serves one queued query between jobs (cutting a running one) through the existing transfer stack, with a new `Purpose::Search` whose body lands in memory like a cover. `src/search_ui.rs` binds the new `Pod` members; following reuses `podcasts::follow`.

**Tech Stack:** Rust `no_std`, embassy, embedded-tls/reqwless (existing `transfer`), Slint, theo-sim.

**Spec:** `docs/superpowers/specs/2026-12-19-podcast-search-design.md`

## Global Constraints

- Endpoint: `https://rss-rf.aerion.me/search/?query=<percent-encoded>`, root GTS R4, no other host.
- Query: trimmed, 1..=64 bytes UTF-8; unreserved ASCII (`A-Za-z0-9-._~`) kept, every other byte `%XX` (uppercase hex).
- At most 20 results; body at most 16 KB (`SEARCH_MAX_BODY = 16 * 1024`); whole search bounded to 20 s on the network side, 30 s on the UI side.
- Titles through `listing::displayed::<SHOW_TITLE_BYTES>` (t-282); feeds must pass `FeedUrl::parse` with page 0.
- UI loop never awaits (ADR-0009); callbacks only queue.
- Copy (exact): « Ajouter une émission », « Rechercher », « Recherche… », « Ajouter », « Suivie », « Aucune émission trouvée », « Pas de Wi-Fi : connecte le pod dans Paramètres › Wi-Fi », « La recherche n'a pas abouti », « Réessayer », « Impossible d'ajouter l'émission ».
- Host builds per `docs/agents/host-build-and-worktrees.md`; `-p` only, never `--workspace`.
- Commits: Conventional Commits with `(t-343)`; the hook needs `Reviewed-by:` or `Review-waived:`. Never flash without an explicit request.
- ADR number: 0058 (0057 is taken by t-396's branch); recheck `git ls-tree --name-only origin/main docs/adr/` before merging.

## Review Focus

1. Search typed while offline, without trusted time or without the card: the screen must leave `searching` (offline state at once, or failed after 30 s), never spin forever. → Task 2 sim test `search_never_answered_fails_after_timeout`, Task 3 `search_ui` uses the same `theo_podcasts::search::Screen` logic (Task 1 test `screen_times_out_unanswered_query`).
2. Two quick searches: the older answer must not replace the newer one. → Task 1 `screen_ignores_stale_answer`.
3. A title with quotes, `’`, emoji surrogate pairs or bidi controls: decoded and sanitised, never tofu-breaking the row or panicking. → Task 1 `parse_decodes_escapes_and_surrogates`, `parse_sanitises_titles`.
4. A search during a download: the download resumes without the 30 s backoff. → Task 3 step "pending search skips the backoff" (board check in Task 3 step 9).
5. Tapping « Ajouter » twice or on a show already followed: one subscription, row « Suivie ». → Task 1 `screen_marks_followed_feed`, Task 2 `follow_twice_keeps_one_show`.

---

### Task 1: `theo_podcasts::search` (URL, parser, screen logic) and the `Search` policy

**Files:**
- Create: `crates/theo-podcasts/src/search.rs`, `crates/theo-podcasts/src/search_tests.rs`
- Modify: `crates/theo-podcasts/src/lib.rs` (pub mod), `crates/theo-podcasts/src/network_policy.rs` (+ `network_policy_tests.rs`)

**Interfaces:**
- Produces:
  - `pub const MAX_QUERY_BYTES: usize = 64; pub const MAX_RESULTS: usize = 20; pub const SEARCH_MAX_BODY: usize = 16 * 1024;`
  - `pub fn query_url(query: &str) -> Result<heapless::String<MAX_URL_BYTES>, SearchError>` (`SearchError::{Empty, TooLong, Body, Json}`, Snafu-free `Copy` enum like `network_policy::Error`).
  - `pub struct Hit { pub title: heapless::String<SHOW_TITLE_BYTES>, pub feed: heapless::String<256>, pub followed: bool }`
  - `pub fn parse(body: &[u8]) -> Result<heapless::Vec<Hit, MAX_RESULTS>, SearchError>`
  - `pub fn show_of(feed: &str) -> Option<[u8; 36]>` (the UUID, via `FeedUrl::parse`).
  - `pub enum Phase { Idle, Searching, Done, Offline, Failed }`
  - `pub struct Answer { pub ticket: u32, pub outcome: Result<heapless::Vec<Hit, MAX_RESULTS>, Phase> }` (`Err` carries `Offline` or `Failed`).
  - `pub struct Screen` — the view the UI binds: `Screen::new(timeout_pushes: u16)`, `fn sent(&mut self, ticket: u32)`, `fn offline(&mut self)`, `fn answer(&mut self, answer: &Answer)` (ignored unless `answer.ticket` is the last sent), `fn tick(&mut self)` (one push; `Searching` past `timeout_pushes` becomes `Failed`), `fn followed(&mut self, feed: &str)`, `fn phase(&self) -> Phase`, `fn hits(&self) -> &[Hit]`.
  - `network_policy::Purpose::Search`.

- [ ] **Step 1: Write the failing tests** in `search_tests.rs` (speculoos, rstest):
  - `query_url_encodes_accents_and_spaces`: `query_url("  été avec ")` → `"https://rss-rf.aerion.me/search/?query=%C3%A9t%C3%A9%20avec"`.
  - `query_url_rejects_empty_and_long`: `""`/`"   "` → `Empty`; 65 × `"a"` → `TooLong`; 64 × `"a"` ok.
  - `parse_reads_title_and_feed`: the real body captured 2026-12-19 for `les odyssees` (store first 3 objects as a fixture string) → 3 hits, first `("Les Odyssées", "https://rss-rf.aerion.me/rss/c361798b-d6e3-4282-ba0a-ebb051b9e424")`, `followed == false`.
  - `parse_empty_array`: `b"[]"` → 0 hits.
  - `parse_decodes_escapes_and_surrogates`: title `"A \"b\" \\ \/ ’ 🎵"` → `A "b" \ / ’ 🎵`.
  - `parse_sanitises_titles`: title with `‮` and `\n` → override dropped, newline as space, trimmed.
  - `parse_drops_bad_feeds_and_duplicates`: `rssUrl` on another host, with `?page=1`, or repeated → dropped; empty title → dropped.
  - `parse_skips_unknown_keys_and_types`: extra keys with numbers, `null`, nested objects/arrays → ignored.
  - `parse_caps_results`: 25 objects → 20 hits.
  - `parse_rejects_malformed`: truncated body, top-level object, trailing garbage, body over `SEARCH_MAX_BODY` → `Json`/`Body`.
  - `screen_ignores_stale_answer`: `sent(1)`, `sent(2)`, `answer(ticket 1)` → still `Searching`; `answer(ticket 2)` → `Done`.
  - `screen_times_out_unanswered_query`: `Screen::new(3)`, `sent(1)`, 3 × `tick()` → `Searching`, 4th → `Failed`.
  - `screen_marks_followed_feed`: after `Done`, `followed(feed)` sets that hit's `followed`.
  - `show_of_reads_uuid`.
  - In `network_policy_tests.rs`: `search_endpoint_accepts_only_search_path` (`/search/?query=x` → `GtsR4`; `/rss/<uuid>` and other hosts with `Search` → `Authority`/`Url`).
- [ ] **Step 2: Run** `RUSTUP_TOOLCHAIN=stable cargo nextest run -p theo-podcasts --target <host> search` → FAIL (module missing).
- [ ] **Step 3: Implement** `search.rs`: a small hand-written byte-level JSON reader (no new dependency): array of objects, string unescape with surrogate pairs, skip any other value; per object keep `title`/`rssUrl`. Titles via `crate::listing::displayed`. Add `(Purpose::Search, "rss-rf.aerion.me") if path.starts_with("/search/?query=") => Root::GtsR4` in `endpoint`; `Redirects::new` treats `Search` like `Cover` (no show check).
- [ ] **Step 4: Run** the same command plus `just test` → PASS; `just lint`.
- [ ] **Step 5: Commit** `feat(podcasts): parse aerion.me show search answers (t-343)`.

### Task 2: Contract, search screen and theo-sim

**Files:**
- Modify: `ui/pod.slint`, `ui/main.slint`, `ui/screens/settings.slint`
- Create: `ui/screens/search.slint`, `tools/theo-sim/src/backend_search.rs` (+ `_tests.rs`), `tools/theo-sim/src/bind_search.rs` (+ `_tests.rs`), `tools/theo-sim/src/ui_search_tests.rs`
- Modify: `tools/theo-sim/src/lib.rs`, `bind.rs`, `backend.rs` (wire-up)
- Read first: `docs/design/README.md`, `ui/screens/wifi.slint` (keyboard use, `WifiScreen` test global, BOOT/PWR), `tools/theo-sim/src/backend_wifi.rs`, `bind_wifi.rs`, `ui_wifi_tests.rs`.

**Interfaces:**
- Consumes: Task 1 `Screen`, `Hit`, `Phase`, `Answer`, `query_url`.
- Produces (contract, ADR-0034, comment each member in `pod.slint`):
  - `export enum SearchState { idle, searching, done, offline, failed }`
  - `export struct SearchResult { title: string, feed: string, followed: bool }`
  - `in property <SearchState> search-state; in property <[SearchResult]> search-results; callback search(string); callback follow-show(string); in property <bool> follow-failed;` (`follow-failed` shows « Impossible d'ajouter l'émission » as a notice until the next search or follow).
  - `Screen.search` in `main.slint`; `SearchScreen` test global exposing `query` (like `WifiScreen`).

- [ ] **Step 1: Write the failing sim tests** (`ui_search_tests.rs`, patterns from `ui_wifi_tests.rs`):
  - `add_show_row_opens_search` (row enabled, click → search screen, keyboard open, `secret` false).
  - `search_submits_on_ok_and_boot`: typing `odys` then ✓ → backend saw `search("odys")`; same with BOOT. Empty or spaces-only query → ✓ not ready.
  - `search_shows_rows_and_followed` (fake answers 3 hits, one followed → « Suivie » dimmed, not clickable; others « Ajouter »).
  - `search_empty_answer_shows_message` → « Aucune émission trouvée ».
  - `search_offline_shows_wifi_hint`, `search_failed_offers_retry` (« Réessayer » resends the last query).
  - `search_never_answered_fails_after_timeout` (fake never answers; advance the tick past 30 s → « La recherche n'a pas abouti »).
  - `follow_marks_row_followed` and `follow_twice_keeps_one_show` (Library gets exactly one new show).
  - `pwr_returns_to_settings_keeping_results_until_left`.
- [ ] **Step 2: Run** `just sim-test` (or the recipe the Wi-Fi UI tests use; see `justfile`) → FAIL.
- [ ] **Step 3: Implement** the contract members, `search.slint` (keyboard with `secret: false`, `max-length: 64`, `ready` on a non-blank query; list rows: title max two lines with the existing row title style, right label « Ajouter » with `Icons.plus` or « Suivie »), settings row enabled and wired (drop the `MVP: t-343` comment), navigation in `main.slint` like Wi-Fi (PWR back to settings, keyboard closed on leaving). theo-sim fake backend: canned hits for a few queries (`odys` → 3 Odyssées hits, one already followed; `zzz` → none; `offline` → offline; `lent` → never answers), follow adds a show to the fake catalogue (idempotent by feed). `bind_search.rs` drives `theo_podcasts::search::Screen` exactly as the firmware will.
- [ ] **Step 4: Run** sim tests → PASS; `just sim-static` screenshot check against `docs/design/screens/` style; `just lint`, `just build`.
- [ ] **Step 5: Commit** `feat(ui): search a show and follow it from Paramètres (t-343)`.

### Task 3: Firmware search in the network task, binding, serial, ADR

**Files:**
- Create: `src/device/network/search.rs`, `src/search_ui.rs`, `docs/adr/0058-search-shows-on-aerion-me.md`
- Modify: `src/device/network.rs` (mod), `src/device/network/catalogue.rs` (serve between jobs), `src/device/network/job.rs` (search cuts), `src/device/network/transfer.rs` (`Search` body in memory), `src/main.rs` (bind), `crates/theo-podcasts/src/setup.rs` (+ tests: `SEARCH <query>`), `src/podcasts.rs` (serial handler), `docs/adr/README.md`

**Interfaces:**
- Consumes: Task 1 (`query_url`, `parse`, `show_of`, `Answer`, `Screen`, `Purpose::Search`, `SEARCH_MAX_BODY`), Task 2 contract.
- Produces:
  - `network::search::request(query: &str) -> Option<u32>` — stores the query (latest wins), returns its ticket, raises the cut, signals `WAKE`. Never blocks.
  - `network::search::answer() -> Option<Answer>` — the latest published answer (copy).
  - `network::search::pending() -> bool`.
  - `SetupCommand::Search(heapless::String<64>)`.

- [ ] **Step 1: Write the failing host test** in `crates/theo-podcasts/src/setup_tests.rs`: `setup_parses_search_query` (`"SEARCH les odyssees"` → `Search("les odyssees")`; `"SEARCH"` → invalid).
- [ ] **Step 2: Run** `cargo nextest run -p theo-podcasts --target <host> setup` → FAIL; implement; PASS.
- [ ] **Step 3: `transfer.rs`:** `Purpose::Search` stores into `buffers.cover` up to `SEARCH_MAX_BODY` (same branch as covers, its own limit; clear at start like covers).
- [ ] **Step 4: `job.rs`:** `aborted()` also resolves while `search::pending()`, so a running sync/download fails as `Error::Network` and keeps its partial.
- [ ] **Step 5: `search.rs` + `catalogue.rs`:** at the top of the `jobs` loop, after the `catalogue_ready` check, `if let Some((ticket, query)) = search::take()` → `serve(stack, buffers, ticket, query)` then `continue`. `serve`: `timed(20, transfer(stack, &url, Purpose::Search, buffers))`, `parse(&buffers.cover)`, then walk `Command::Subscription` (via `domain`) and set `followed` where `show_of` matches; publish `Answer { ticket, Ok(hits) }`, or `Err(Phase::Failed)` on any error (log the error and the query at `info`). In the `Err(error)` branch of `jobs`, after `domain(Command::Abort)`, `if search::pending() { continue; }` (no backoff, `failure` unchanged). When `catalogue_ready()` is false and a search is pending, publish `Err(Phase::Offline)` for it at once (the idle wakes on `WAKE`).
- [ ] **Step 6: `search_ui.rs`** (pattern: `wifi_ui.rs`): holds `theo_podcasts::search::Screen::new(120)` (30 s at 4 pushes/s); `on_search` → `network::link()` offline ⇒ `screen.offline()`, else `screen.sent(network::search::request(&q)?)`; `on_follow_show` → spawn-free: queue through the existing UI → podcasts path used by other `Pod` callbacks (see how `unfollow` is invoked from `src/pod.rs`), on `Ok` `screen.followed(feed)`, on `Err` set `follow-failed`; `push(pod, screen)` from the 250 ms tick: `answer()` into `screen`, `tick()`, write `search-state`/`search-results` (update the model in place with `crate::pod::sync`, keyed by feed). Wire in `src/main.rs` beside `wifi_ui`.
- [ ] **Step 7: Serial** `SEARCH <query>` in `src/podcasts.rs`: `request`, then poll `answer()` every 250 ms for up to 30 s, log each hit `title — feed` and `followed`.
- [ ] **Step 8: ADR-0058** (use `common:new-adr` format of 0051/0052): source `rss-rf.aerion.me/search/`, undocumented third-party risk and fallback (t-431), `Purpose::Search` pinned, a search cuts a job and skips the backoff, query logged, no parental gate. Add to `docs/adr/README.md`.
- [ ] **Step 9: Verify:** `just fmt`, `just check`, `just test`, `just lint`, `just build`, `just frame-check` (network task changed). Note the network future size log stays under `NETWORK_FUTURE_BYTES` (check `future_bytes` with `just build` output or the size note in the commit). Board run only if the user asks: then `SEARCH les odyssees` during a download, expect hits logged and the download resuming within seconds.
- [ ] **Step 10: Commit** `feat(network): search shows on aerion.me from the pod (t-343)` and `docs(adr): record the show search source (t-343)`.
