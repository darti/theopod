# Download Window Implementation Plan (t-463)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Download automatically only the 5 newest unread episodes of each show, refilled as episodes are read, and download a tapped older episode next.

**Architecture:** The catalogue states do not change: every unread episode stays `Queued` as today (no migration; the board's catalogue of hundreds of queued episodes is handled at once). Only the picker changes. `NextJob` walks the shows in id order and, in each, the unread keys of `SHOW_INDEX` newest first, with a **key cursor** (the last index key visited plus how many unread keys it has counted), so a read, a download or a new episode between two calls never skips or repeats one. The first `AUTO_DOWNLOADS` unread keys of a show are its window; downloaded ones count toward it. A RAM-only `wanted` episode, set by `Command::Want`, is offered once, right after the kept partial.

**Tech Stack:** Rust `no_std`, redb catalogue (`crates/theo-podcasts`), embassy network task (`src/device/network/`), Slint UI (`ui/`), host simulator (`tools/theo-sim`).

**Spec:** user decisions on t-463 (2026-12-21): N = 5 per show; refill as episodes are marked read; tapping a not-downloaded episode downloads it next, **after the running download ends** (no cut, nothing lost); every not-downloaded unread row shows « Télécharger » instead of « Lire » (no « En attente » label). Code map: `catalogue_shows.rs` (`SHOW_INDEX` key `(show u64, dated u8, date i64, id u64)`, value 1 = unread, `MAX_VISITED` = 32, `shows_indexed`), `subscriptions.rs::subscription_after`, `runtime.rs` `Command::NextJob` / `next_job` (~901), `resume.rs::kept` (exists), `worker.rs::download_one`, `download.rs` admission (`Admit::Skip` for a removed or erasing show), `src/device/network/catalogue.rs::jobs` (`download_after`), `src/device/library.rs::list` (drives `IndexShows`).

## Global Constraints

- `pub const AUTO_DOWNLOADS: u8 = 5` in `crates/theo-podcasts/src/catalogue_window.rs`, re-exported at the crate root; the simulator imports it (it already depends on `theo-podcasts`).
- Every `NextJob` reply stays bounded: one show, at most `MAX_VISITED` index keys and `AUTO_DOWNLOADS` episode record reads, one read transaction. A show not finished within the bound returns its cursor and continues on the next call.
- No catalogue schema or state-table change; `valid_transition` unchanged.
- `wanted` is one RAM slot: a later `Want` replaces it, a reboot forgets it, it is taken when offered (one shot).
- `network::want` never cuts the running job.
- UI strings through `Tr` in every language, in the same change (`just test`, `ui_strings` tests).
- No unbounded wait in the UI loop (ADR-0009): the tap only queues a library action.
- Regression tests tagged `// Regression (t-463): ...` in side-by-side `*_tests.rs`.
- Conversions between `usize` and `u8` use `u8::try_from`, never `as`.
- Verification after each of Tasks 1–3: `just fmt`, `check`, `test`, `lint`, `test-catalogue-bounds`; Task 3 and Task 5 add `just build` and `just frame-check`.

## Review Focus

1. A show whose newest 32+ episodes are read: the walk stops at `MAX_VISITED`, returns its cursor, and the next call continues to the unread ones (no silent starvation). Tests in Tasks 1 and 2.
2. Undated episodes (`dated = 0`) come after dated ones (reverse key order). Test in Task 1.
3. A failing episode must not block the rest of its window or the next shows: the key cursor is already past it; it is offered again on the next pass. Test in Task 2.
4. `wanted` that is downloading, downloaded, read, of a removed or erasing show, or that fails: offered at most once per tap, never a loop. Tests in Task 3.
5. Show index not yet backfilled: `NextJob` replies `done` with no job; the backfill's end wakes the jobs loop. Tests in Tasks 2 and 4.

---

### Task 1: The unread keys of a show

**Files:**
- Create: `crates/theo-podcasts/src/catalogue_window.rs`, `crates/theo-podcasts/src/catalogue_window_tests.rs`
- Modify: `crates/theo-podcasts/src/catalogue.rs` (module declaration), `crates/theo-podcasts/src/lib.rs` (re-export), `justfile` (`test-catalogue-bounds` filter: add `window_`)

**Interfaces:**
- Produces:
  - `pub const AUTO_DOWNLOADS: u8 = 5;`
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct ShowKey { pub dated: u8, pub date: i64, pub id: EpisodeId }` — a `SHOW_INDEX` key without its show.
  - `pub enum WindowEnd { Full, Exhausted, Bounded(ShowKey) }` — `Full`: `max` keys emitted; `Exhausted`: no older key in the show; `Bounded(last)`: `MAX_VISITED` keys visited, `last` is the last one visited (resume strictly below it).
  - `impl Catalogue { pub fn unread_below(&mut self, show: SubscriptionId, below: Option<ShowKey>, max: u8, emit: impl FnMut(ShowKey)) -> Result<WindowEnd, Error> }` — reverse range over `SHOW_INDEX` from `(show, below)` excluded (or the show's newest key), keys with value 1 only, at most `MAX_VISITED` keys visited, reads keys only. `Err(InvalidState)` until `shows_indexed`.

- [ ] **Step 1: Failing tests** in `catalogue_window_tests.rs`, using the catalogue fixtures of `catalogue_shows_tests.rs`:
  - `window_seven_unread_emits_five_newest` — 7 dated unread, `max = 5` → the 5 newest ids newest first, `Full`.
  - `window_skips_read_episodes` — newest 3 read, then 4 unread → those 4, `Exhausted`.
  - `window_undated_after_dated` — 2 dated + 4 undated unread → the 2 dated then 3 undated.
  - `window_equal_dates_order_by_id` — same date → higher id first.
  - `window_other_show_ignored` — show B's keys never appear in show A's walk, from the top or from a cursor.
  - `window_below_resumes_strictly_after_the_key`.
  - `window_visits_at_most_max_visited` — `MAX_VISITED - 1` read then 1 unread → emitted; `MAX_VISITED` read then 1 unread → nothing emitted, `Bounded(last read key)`; a second call from that key emits the unread one.
  - `window_max_zero_emits_nothing`.
  - `window_before_backfill_is_invalid_state`.
- [ ] **Step 2:** `cargo test -p theo-podcasts window_` on the host (see `docs/agents/host-build-and-worktrees.md`) → FAIL, `unread_below` not defined.
- [ ] **Step 3:** Implement, mirroring `show_episodes`' `begin()` / `finish()` and view handling.
- [ ] **Step 4:** Tests pass; `just test-catalogue-bounds` runs the `window_` tests.
- [ ] **Step 5:** Commit `feat(podcasts): walk a show's unread keys (t-463)`.

### Task 2: `NextJob` walks the windows with a key cursor

**Files:**
- Modify: `crates/theo-podcasts/src/runtime.rs` (`Command::NextJob`, `Reply::Job`, `next_job`), `crates/theo-podcasts/src/worker.rs` (`download_one`), `crates/theo-podcasts/src/media_test_support.rs` (`queued()` indexes the shows), `src/device/network/catalogue.rs` (`download_after`), `src/device/network/audio.rs` (match arms), `crates/theo-podcasts/ARCHITECTURE.md`, `tools/theo-sim/src/backend.rs` (download tick ~291-299)
- Test: `runtime_tests.rs`, `runtime_fault_tests.rs`, `worker_tests.rs`, `scale_tests.rs`, `tools/theo-sim/src/backend_tests.rs`

**Interfaces:**
- Consumes: `unread_below`, `ShowKey`, `WindowEnd`, `AUTO_DOWNLOADS` (Task 1); `subscription_after` (`subscriptions.rs`).
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct JobCursor { pub show: SubscriptionId, pub below: Option<ShowKey>, pub taken: u8 }` in `runtime.rs` (`taken` = unread keys of the show counted so far, ≤ `AUTO_DOWNLOADS`).
  - `Command::NextJob(Option<JobCursor>)`; `Reply::Job { job: Option<DownloadJob>, after: Option<JobCursor>, done: bool }`.
  - `pub async fn download_one<I: DownloadIo>(io: &mut I, after: &mut Option<JobCursor>) -> Result<bool, Error>`: it stores the reply's `after` before any I/O, also when `job` is `None` and `done` is false (loop again).
- `next_job(catalogue, after)` algorithm:
  1. Index not backfilled → `job: None, after: None, done: true`.
  2. Cursor = `after`, or `(first subscription, None, 0)`; no subscription → `done: true`. A cursor whose show is gone starts the next subscription after it.
  3. `unread_below(show, below, AUTO_DOWNLOADS - taken)`. For each key in order: `taken += 1`; read the record; unread and `Queued` → `job`, `after = (show, Some(key), taken)`, stop.
  4. No job: `Bounded(last)` → `job: None, after = (show, Some(last), taken), done: false`; `Full` or `Exhausted` → `after = (next subscription, None, 0)`, `done` when there is none.
  The kept-partial offer stays first, unchanged.

- [ ] **Step 1: Failing tests** (`runtime_tests.rs`; set explicit published dates)
  - `// Regression (t-463): a show's whole feed was downloaded` — `next_job_offers_only_five_newest_unread_per_show`: one show, 8 queued → walking to `done` yields the 5 newest, newest first.
  - `next_job_refills_window_after_mark_read`: after a pass, `MarkRead` of the newest → the next pass offers the 6th newest.
  - `next_job_mark_read_mid_pass_skips_nothing`: `MarkRead` of an already offered episode between two calls → the remaining window episodes are each offered once.
  - `next_job_new_episode_mid_pass_repeats_nothing`: a newer episode synced between two calls → no episode offered twice in the pass.
  - `next_job_walks_every_show`: A (2 unread), B (6) → A's 2, then B's 5 newest; `done` after B.
  - `next_job_counts_downloaded_in_window`: newest is `Available` → the next 4 queued, not the 6th.
  - `next_job_failed_episode_does_not_block`: fail the 2nd → the 3rd to 5th then the next show are offered; the 2nd is offered again on the next pass.
  - `next_job_all_five_fail_moves_to_next_show`.
  - `next_job_continues_past_visited_bound`: 32 newer read then 2 unread → a reply with no job and `done: false`, then the 2 unread.
  - `next_job_cursor_of_unfollowed_show_moves_on`.
  - `next_job_without_subscriptions_is_done`; `next_job_before_show_backfill_is_done`.
  - Update every existing user of `NextJob` and `queued()` (`runtime_tests.rs` ~84, 197, 223-228, 589, 604, 650, 697-757, 970 name table, 1038; `runtime_fault_tests.rs:139`; `worker_tests.rs` 174-233, 352, 377, 404; `scale_tests.rs`); `queued()` calls `index_shows` until done. `job_continuations_visit_every_queued_episode_in_one_page` becomes `job_continuations_visit_each_window`. The kept-partial test at ~702-757 uses explicit dates.
  - `worker_tests.rs`: `failed_first_episode_does_not_block_later_queued_audio` on the cursor type; `download_one_loops_on_a_bounded_reply`.
  - `scale_tests.rs`: `next_job_pass_at_scale` — 20 shows × 60 episodes, half read → a pass offers ≤ 5 per show, each reply within the bound, total replies ≤ shows × (1 + 60 / 32 + 5).
  - Sim (`backend_tests.rs`): `backend_downloads_only_five_newest_per_show` and `backend_refills_after_mark_played` — same 8-episode case as the runtime test.
- [ ] **Step 2:** Tests fail (type and behaviour).
- [ ] **Step 3:** Implement. `jobs()`: `download_after: Option<JobCursor>`, reset to `None` on `SPACE` and at the end of a pass as today. Sim tick: per show in id order, among its 5 newest not-played episodes, the first queued one (`AUTO_DOWNLOADS` imported); the comment names `next_job`. `ARCHITECTURE.md`: the `NextJob` / `download_one` lines.
- [ ] **Step 4:** `just test`, `just check`, `just lint`, `just test-catalogue-bounds` pass.
- [ ] **Step 5:** Commit `feat(podcasts): download only each show's five newest unread episodes (t-463)`.

### Task 3: A wanted episode comes next

**Files:**
- Modify: `crates/theo-podcasts/src/runtime.rs` (field `wanted: Option<EpisodeId>`, `Command::Want(EpisodeId)`, `NextJob` handler), `crates/theo-podcasts/src/setup.rs` (`SetupCommand::Download(EpisodeId)`, line `DOWNLOAD <id>`), `src/podcasts.rs` (dispatch), `src/device/network/audio.rs` (log arm)
- Test: new `crates/theo-podcasts/src/runtime_want_tests.rs` (`runtime_tests.rs` is already 1475 lines), `setup_tests.rs`, the name table in `runtime_tests.rs`

**Interfaces:**
- Produces:
  - `Command::Want(EpisodeId)`:
    - unknown, read, or of a removed or erasing show → `Reply::Rejected`;
    - unread `Missing` → `Queued` via `transition_audio`, then `wanted`, `Reply::Done`;
    - unread `Queued` → `wanted`, `Reply::Done`;
    - unread `Downloading` → `Reply::Done`, no change;
    - `Available`, `Deleting`, `Reclaimed` → `Reply::Rejected`.
    A rejected `Want` changes nothing.
  - `NextJob` order: (1) the kept partial, as today (if it is `wanted`, clear `wanted`); (2) `wanted.take()`, if its record is still unread and `Queued` → its job, `after` unchanged, `done: false`; (3) `next_job`.
  - `wanted` is also cleared by `MarkRead` of it.
  - USB `DOWNLOAD <id>` sends `Want` and prints `OK` or `ERR`, like `READ`.

- [ ] **Step 1: Failing tests** (`runtime_want_tests.rs`)
  - `// Regression (t-463): an old episode could not be downloaded` — `want_moves_an_old_episode_ahead_of_the_window`: 8 queued, `Want(oldest)` → the next job is the oldest, then the window.
  - `want_of_missing_queues_it`: the state is `Queued` afterwards.
  - `want_rejected_cases_change_nothing` (rstest: available, read, unknown, removed show, erasing show, reclaimed).
  - `want_of_downloading_is_done_without_change`.
  - `want_is_offered_once` — the wanted job's download fails → the next `NextJob` is the window, not the wanted one again.
  - `want_skipped_by_admission_is_not_reoffered`.
  - `want_after_want_replaces`.
  - `kept_partial_comes_before_wanted` — a kept partial of another episode resumes first, then the wanted one.
  - `want_of_the_kept_partial_resumes_it` — range intact, `wanted` cleared.
  - `want_then_mark_read_clears_it`.
  - `setup_tests.rs`: `DOWNLOAD 42` parses; `DOWNLOAD` and `DOWNLOAD x` are refused.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** `just test`, `check`, `lint`, `build`, `test-catalogue-bounds`, `frame-check` pass.
- [ ] **Step 5:** Commit `feat(podcasts): download a wanted episode next (t-463)`.

### Task 4: Tap to download

**Files:**
- Modify: `ui/pod.slint` (`callback download(int);`, header comment of id callbacks), `ui/screens/episodes.slint` (`enables` / `run`, first-enabled focus), `ui/screens/episode-row.slint` (`EpisodeCopy.download`), `src/pod.rs` (`on_download`), `src/device/library.rs` (`Action::Download(EpisodeId)`; on `IndexShows` → `Done`, call `network::jobs_changed()`), `src/device/network.rs` (`want`, `jobs_changed`), `tools/theo-sim/src/bind.rs` (`Intent::Download`), `tools/theo-sim/src/backend.rs` (`want`), `tools/theo-sim/src/ui_strings.rs`, `tools/theo-sim/ARCHITECTURE.md`
- Test: `tools/theo-sim/src/ui_tests.rs`, `ui_states_tests.rs`, `backend_tests.rs`

**Interfaces:**
- Consumes: `Command::Want` (Task 3).
- Produces:
  - In an expanded row, the first button: « Lire » / "Play" when downloaded; « Télécharger » / "Download" when unread and not downloaded (queued or failed), calls `Pod.download(ep.id)` and collapses nothing; disabled while downloading. Read, not downloaded rows keep a disabled « Lire ».
  - `pub async fn want(id: EpisodeId) -> Result<(), ()>` in `network.rs`: sends `Command::Want`, then signals `WAKE`. No `SPACE`, no `SYNC`, no `abort_job`.
  - `pub fn jobs_changed()`: sets `SPACE`, signals `WAKE`.
  - Sim backend `want(id)`: the episode downloads after the running one.

- [ ] **Step 1: Failing tests**
  - `ui_tests.rs`: an expanded queued row shows « Télécharger » and records `download 101`; a downloaded row shows « Lire »; a downloading row's button is disabled; the default focus follows the first enabled button.
  - `backend_tests.rs`: `backend_download_starts_the_tapped_episode_next` — 8 queued, one downloading, tap the oldest → it downloads right after the running one, which completes.
  - `ui_strings` tests cover the new `Tr` entry in every language.
- [ ] **Step 2:** Fail. **Step 3:** Implement. Read `docs/design/README.md` first; reuse the existing button component, no new style; add a screenshot to `docs/design/screens/` if the README requires one for a changed screen.
- [ ] **Step 4:** `just test`, `check`, `lint`, `build`, `frame-check`.
- [ ] **Step 5:** Commit `feat(ui): tap to download an episode (t-463)`.

### Task 5: ADR

**Files:**
- Create: `docs/adr/0066-download-a-window-of-each-show.md` (0066 is the next free number on 2026-12-21; recheck with `git ls-tree --name-only origin/main docs/adr/` before merging), README row
- Modify: ADR-0017 (admission to `Queued` no longer means downloaded soon), ADR-0029 (a wanted episode comes after the kept partial, never discards it)

- [ ] **Step 1:** Write the ADR:
  - Context: the Dec 21 board run queued whole feeds (~25 episodes/h, ~70 MB each).
  - Decision: a window of 5 per show with a key cursor; a one-shot RAM `wanted` after the kept partial, with no cut; no state change; USB `DOWNLOAD`.
  - Consequences:
    - older episodes download only on a tap;
    - a failed tapped episode needs a new tap;
    - a reboot forgets `wanted`;
    - a permanently failing episode keeps its window slot;
    - card space is unbounded: 5 × shows;
    - wake playlist rows outside a window do not download.
  - Rejected:
    - a new admission rule: it needs a migration;
    - a rank cursor: it skips or repeats;
    - cutting the running job on a tap: it loses progress.
- [ ] **Step 2:** `just fmt`, `check`, `test`, `lint`, `build`, `test-catalogue-bounds`, `frame-check` all pass.
- [ ] **Step 3:** Commit `docs(adr): download a window of each show (t-463)`.
