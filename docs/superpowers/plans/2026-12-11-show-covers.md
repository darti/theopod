# Show Covers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The player screen shows the cover of the playing show, fetched from the feed's `itunes:image`, decoded to 96x96 RGB565 and kept on the SD card.

**Architecture:** The feed parser keeps the channel artwork URL in the SYNC checkpoint (v3). After each sync pass the network task fetches each changed cover (`Purpose::Cover`, 200x200 progressive JPEG), decodes and scales it with `theo_podcasts::cover`, and stores it in two lazily created catalogue tables through new `runtime::Command`s. The catalogue mirror loads the playing show's cover in bounded chunks; `src/pod.rs` binds it to a new `Pod.now-playing-cover` image.

**Tech Stack:** Rust 2024 `no_std`, `zune-jpeg 0.5.15` (`default-features = false`), redb, embassy, Slint 1.18 software renderer, speculoos, `just`.

**Spec:** `docs/superpowers/specs/2026-12-11-show-covers-design.md`

## Global Constraints

- Oku task `t-265` (active). One sub-task per plan task, created in Task 1, closed as each lands; t-265 closes only after the merge into `main`.
- Decoder budget 32 KiB (measured 29,176 B on xtensa): the `zune-jpeg` decoder is always boxed in PSRAM (allocator parameter), never on the stack nor inside the network future (ADR-0045).
- Branch `t-265-feature/show-covers` in a worktree; read `docs/agents/host-build-and-worktrees.md` first. Commit the spec and this plan in Task 1.
- ADR: next free number from `git ls-tree --name-only origin/main docs/adr/` (0043 locally on 2026-12-11; `git fetch` failed with a key error, recheck before merging).
- Constants: `COVER_SIDE = 96`, `COVER_BYTES = 96 * 96 * 2 = 18_432` (RGB565, little-endian `u16`), `COVER_CHUNK = 4096`, `COVER_CHUNKS = 5`, `COVER_URL_BYTES = 256`, `COVER_MAX_JPEG = 64 * 1024`, `COVER_MAX_SIDE = 600`, fetched preset `200x200`.
- Hosts for `Purpose::Cover`: `api.radiofrance.fr` when the path starts with `/v1/services/embed/image/`, `www.radiofrance.fr` when it starts with `/s3/`; both `Root::IsrgX1`. Nothing else.
- A cover failure is logged and never returned as a sync, download or listing error.
- No unbounded wait in the UI loop (ADR-0009); every storage access is a `storage::command` (2.5 s bound).
- Never flash or monitor; the board check (Task 8, last step) is the user's.
- Tests: side-by-side `*_tests.rs`, speculoos, names `<unit>_<scenario>_<expected_result>`, regressions tagged `// Regression (t-265): ...`. No `.unwrap()`/`.expect()` outside tests, no `as` casts for narrowing (`try_from`).
- Commits: Conventional Commits with `(t-265)`, `Review-waived: branch reviewed before merge` on intermediate commits, no `Co-Authored-By`. The squash commit carries `Reviewed-by: …` after `/review`.

## Review Focus

1. A feed whose `itunes:image` href is longer than 256 bytes, empty, or not https: the sync succeeds, the show has no cover (Task 2 `feed_cover_too_long_is_empty_not_an_error`).
2. An image that is not JPEG, is truncated, is larger than 600x600 or is bigger than 64 KiB: no cover stored, no panic, the sync result unchanged (Task 4 `decode_*`, Task 6 `cover_store_over_limit_refuses`).
3. Power lost between cover chunks: the next read sees "no cover", never mixed pixels, and the next sync refetches (Task 5 `cover_torn_write_reads_none`).
4. A cover URL that changes in the feed: the new image replaces the old one; an unchanged URL is never fetched again (Task 5 `next_cover_job_*`).
5. Playing an episode of a show other than the one selected in the Library, then changing the selection: the cover stays the playing show's (Task 7 manual check in the sim, `listed_show` lookup at play time).

## File Map

- Modify `crates/theo-podcasts/src/radio_france.rs` (+ tests): channel cover URL.
- Modify `crates/theo-podcasts/src/sync.rs` (+ tests): checkpoint v3, `titled` -> `current`.
- Create `crates/theo-podcasts/src/cover.rs` (+ `cover_tests.rs`, fixtures `crates/theo-podcasts/fixtures/cover-*.jpg`): URL preset, decode, scale.
- Create `crates/theo-podcasts/src/catalogue_covers.rs` (+ tests); modify `tables.rs`.
- Modify `crates/theo-podcasts/src/runtime.rs` (+ tests), `network_policy.rs` (+ tests).
- Modify `src/device/network.rs`, `src/device/network/transfer.rs`, `src/device/library.rs`, `src/pod.rs`.
- Modify `ui/pod.slint`, `ui/screens/player.slint`; `tools/theo-sim/src/{bind.rs,backend.rs,catalogue.rs}`.
- Create `docs/adr/0045-fetch-show-covers.md`; modify `docs/adr/README.md`, `crates/theo-podcasts/Cargo.toml`, `Cargo.toml`, `Cargo.lock`, `deny.toml` if a license is new.

---

### Task 1: Decoder gate and ADR

The gate: if `zune-jpeg` does not build for `xtensa-esp32s3-none-elf` without `std`, or its decoder state is over 32 KiB (raised from 16 KiB by the user after the measurement: 29,176 B on xtensa, 29,424 B on the host), stop and report (fallback: a baseline-only decoder cannot read these progressive files, so the alternative is a host-side thumbnail service, the user's call).

**Files:** `Cargo.toml`, `crates/theo-podcasts/Cargo.toml`, `crates/theo-podcasts/src/cover.rs` (skeleton), `cover_tests.rs`, fixtures, `docs/adr/0045-fetch-show-covers.md`, `docs/adr/README.md`.

**Interfaces:**
- Produces: workspace dep `zune-jpeg = { version = "0.5.15", default-features = false }`; `theo_podcasts::cover` module; fixtures.

- [ ] **Step 1:** Create the worktree and branch, commit spec and plan (the Oku sub-tasks t-265 › Tasks 1-8 already exist).
- [ ] **Step 2:** Generate fixtures (synthetic, no Radio France artwork in the repo):
  `magick -size 200x200 gradient:red-blue -interlace JPEG -quality 80 crates/theo-podcasts/fixtures/cover-progressive-200.jpg`,
  same with `-interlace none` for `cover-baseline-200.jpg`, `-size 601x601` for `cover-too-large.jpg`, and `head -c 1000` of the first for `cover-truncated.jpg`. Record the commands in a comment at the top of `cover_tests.rs`.
- [ ] **Step 3:** Add the dependency; write `cover_decoder_state_fits_budget` asserting `size_of::<zune_jpeg::JpegDecoder<zune_core::bytestream::ZCursor<&[u8]>>>() <= 32 * 1024` (adjust the type to the crate's 0.5 API) and print the size.
- [ ] **Step 4:** `just test` passes the test; `just build` passes with `theo-podcasts` pulling `zune-jpeg` (the module must be referenced so it links). Record both sizes (decoder state, firmware image delta) for the ADR.
- [ ] **Step 5:** Write the ADR (status Proposed): decisions of the spec's Design section, the checked facts, the decoder size, the image delta; add it to `docs/adr/README.md`. `just audit` passes.
- [ ] **Step 6:** Commit `build(podcasts): add zune-jpeg for show covers (t-265)`.

### Task 2: Parse the channel cover URL

**Files:** `crates/theo-podcasts/src/radio_france.rs`, `radio_france_tests.rs`.

**Interfaces:**
- Produces: `pub const COVER_URL_BYTES: usize = 256;` (in `cover.rs`, re-used here) and `RadioFranceFeed::cover(&self) -> &str`.

- [ ] **Step 1: Failing tests**
  - `feed_channel_itunes_image_is_cover`: `<rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel><itunes:image href="https://api.radiofrance.fr/v1/services/embed/image/x?preset=568x568"/></channel></rss>` -> `cover() == that URL`.
  - `feed_item_itunes_image_is_not_cover`: the same element inside `<item>` only -> `""`.
  - `feed_first_cover_wins`: two channel `itunes:image` -> the first.
  - `feed_cover_too_long_is_empty_not_an_error`: href of 257 bytes -> `""`, `finish()` is `Ok`.
  - `feed_cover_wrong_namespace_is_ignored`: `<foo:image href=…>` with another namespace -> `""`.
  - `real_feed_cover_survives_reset`: `fixtures/radio-france-page0.xml` -> starts with `https://api.radiofrance.fr/v1/services/embed/image/`.
- [ ] **Step 2:** Run `just test`; they fail (no `cover`).
- [ ] **Step 3:** Add `cover: String<COVER_URL_BYTES>` to `RadioFranceFeed`, set in the `channel_child` branch of `process_tag` when `local_name(name) == "image"` and the namespace is `ITUNES`, from `href`, only when empty; too long -> stays empty. Add it to `init_in_place` and `reset` (exhaustive lists).
- [ ] **Step 4:** `just test` passes.
- [ ] **Step 5:** Commit `feat(podcasts): keep the channel cover URL (t-265)`.

### Task 3: Checkpoint v3

**Files:** `crates/theo-podcasts/src/sync.rs`, `sync_tests.rs`, `subscriptions.rs` if it reads `titled`.

**Interfaces:**
- Consumes: `RadioFranceFeed::cover`.
- Produces: `Checkpoint { …, cover: String<COVER_URL_BYTES>, current: bool }` (`titled` renamed `current`); `VERSION_COVERED: u8 = 3`, encode always v3 (5 strings).

- [ ] **Step 1: Failing tests**
  - `checkpoint_v3_round_trips_cover`.
  - `checkpoint_v2_decodes_not_current_with_title`: a v2 record keeps its title, `cover` empty, `current == false`.
  - `checkpoint_v1_decodes_not_current` (adapt the existing v1 test).
  - `conditional_after_v2_prior_is_unconditional`: a v2 prior with one page sends no validators.
  - `end_page_stores_cover_of_first_page`.
- [ ] **Step 2:** `just test` fails.
- [ ] **Step 3:** Implement; `end_page` sets `cover` and `current = true` on page 0; update `init_idle`/`restart` destructures.
- [ ] **Step 4:** `just test`, then `just test-catalogue-bounds` pass.
- [ ] **Step 5:** Commit `feat(podcasts): store the cover URL in the sync checkpoint (t-265)`.

### Task 4: Decode and scale a cover

**Files:** `crates/theo-podcasts/src/cover.rs`, `cover_tests.rs`.

**Interfaces:**
- Produces:
  - `pub fn fetch_url(url: &str) -> Option<heapless::String<COVER_URL_BYTES>>`: `None` unless `https://`; replaces `preset=568x568` with `preset=200x200`, else returns the URL unchanged.
  - `pub struct CoverPixels(pub AllocVec<u8>)` of exactly `COVER_BYTES` (PSRAM allocator generic like `listing::Library`).
  - `pub fn decode<A: Allocator + Clone>(jpeg: &[u8], alloc: A) -> Result<CoverPixels<A>, CoverError>`.
  - `#[derive(Debug, PartialEq)] pub enum CoverError { Format, TooLarge, Memory }`.

- [ ] **Step 1: Failing tests**
  - `fetch_url_568_preset_becomes_200`, `fetch_url_other_url_unchanged`, `fetch_url_http_is_none`.
  - `decode_progressive_200_gives_96x96_rgb565`: length `COVER_BYTES`; pixel (0,0) red-dominant and (95,95) blue-dominant (gradient fixture).
  - `decode_baseline_200_gives_96x96_rgb565`.
  - `decode_truncated_is_format_error`, `decode_not_jpeg_is_format_error` (`b"<html>"`), `decode_601_is_too_large` (dimensions checked from the header before decoding: `DecoderOptions` max width/height = `COVER_MAX_SIDE`).
  - `decode_grayscale_gives_grey_pixels` (fixture from `magick … -colorspace Gray`).
- [ ] **Step 2:** `just test` fails.
- [ ] **Step 3:** Allocate the decoder in PSRAM via the allocator parameter (29 KiB: never on the stack, never held in the network future). Decode to RGB (`ColorSpace::RGB`), then box-filter scale to 96x96 (each output pixel averages the source rectangle `[x*w/96, (x+1)*w/96)`; `u32` sums), pack RGB565. A non-square source is scaled to the square (covers are square; record it in the ADR).
- [ ] **Step 4:** `just test` passes; `just lint`.
- [ ] **Step 5:** Commit `feat(podcasts): decode show covers to 96x96 RGB565 (t-265)`.

### Task 5: Cover tables in the catalogue

**Files:** `crates/theo-podcasts/src/tables.rs`, create `catalogue_covers.rs` + `catalogue_covers_tests.rs`.

**Interfaces:**
- Produces (methods on `Catalogue`, one commit each):
  - `COVER_SOURCES: TableDefinition<u64, &str>` ("cover_sources"), `COVER_PIXELS: TableDefinition<(u64, u8), &[u8]>` ("cover_pixels"); not opened by `validate`, no schema bump.
  - `pub struct CoverScan { pub job: Option<(SubscriptionId, String<COVER_URL_BYTES>)>, pub resume: Option<SubscriptionId> }`.
  - `pub fn next_cover_job(&mut self, after: Option<SubscriptionId>, scratch: &mut [u8]) -> Result<CoverScan, Error>`: `job` is the first subscription after `after` whose checkpoint cover is non-empty and differs from its `COVER_SOURCES` row; a call examines at most 8 subscriptions, and `resume` is the last one examined when more remain (both `None` at the end).
  - `pub fn begin_cover(&mut self, show: SubscriptionId) -> Result<(), Error>` (removes the source row).
  - `pub fn put_cover_chunk(&mut self, show: SubscriptionId, index: u8, bytes: &[u8]) -> Result<(), Error>` (`index < COVER_CHUNKS`, `bytes.len() <= COVER_CHUNK`, else `Error::InvalidState`).
  - `pub fn finish_cover(&mut self, show: SubscriptionId, url: &str) -> Result<(), Error>` (refuses unless all 5 chunks exist with total `COVER_BYTES`).
  - `pub fn cover_chunk(&mut self, show: SubscriptionId, index: u8, out: &mut [u8]) -> Result<Option<usize>, Error>` (`None` when the source row is missing).

- [ ] **Step 1: Failing tests**: `next_cover_job_new_cover_is_listed`, `next_cover_job_stored_same_url_is_skipped`, `next_cover_job_changed_url_is_listed`, `next_cover_job_no_cover_is_skipped`, `next_cover_job_resumes_after_eight`, `cover_round_trip_reads_all_chunks`, `cover_torn_write_reads_none` (begin + 3 chunks, no finish), `finish_cover_missing_chunk_refuses`, `cover_tables_absent_on_old_catalogue_reads_none` (fresh schema-5 catalogue opened without the tables).
- [ ] **Step 2:** `just test` fails.
- [ ] **Step 3:** Implement; a missing table reads as empty (`TableDoesNotExist` -> `None`).
- [ ] **Step 4:** `just test`, `just test-catalogue-bounds` pass.
- [ ] **Step 5:** Commit `feat(podcasts): store show covers in the catalogue (t-265)`.

### Task 6: Runtime commands and network policy

**Files:** `runtime.rs` (+ tests), `network_policy.rs` (+ tests).

**Interfaces:**
- Consumes: Task 5 methods, `cover::COVER_CHUNK`.
- Produces:
  - `pub type CoverChunk = heapless::Vec<u8, COVER_CHUNK>;`
  - `Command::NextCover(Option<SubscriptionId>)` -> `Reply::Cover(CoverScan)` ; `Command::CoverStart(SubscriptionId)` -> `Done`; `Command::CoverChunk { show, index: u8, bytes: CoverChunk }` -> `Done`; `Command::CoverEnd { show, url: String<COVER_URL_BYTES> }` -> `Done`; `Command::ReadCover { show, index: u8 }` -> `Reply::CoverChunk(Option<CoverChunk>)`.
  - `Purpose::Cover`; `endpoint` accepts the two hosts of the Global Constraints, `Redirects` follows the 301 between them.

- [ ] **Step 1: Failing tests**: one `runtime_*` test per command (happy path through `Runtime::handle`), `runtime_cover_chunk_bad_index_is_rejected`; policy: `cover_api_embed_path_is_isrg`, `cover_s3_path_is_isrg`, `cover_other_path_is_authority_error`, `cover_audio_host_is_authority_error`, `audio_radiofrance_www_still_refused`, `cover_redirect_api_to_s3_is_followed`.
- [ ] **Step 2:** `just test` fails.
- [ ] **Step 3:** Implement; check `size_of::<Command>()` does not grow past its current size by more than the `CoverChunk` (assert in a test, as t-162 does if such a test exists, otherwise add `command_size_stays_bounded` with today's value + 4 KiB).
- [ ] **Step 4:** `just test` passes.
- [ ] **Step 5:** Commit `feat(podcasts): add cover commands and the cover fetch policy (t-265)`.

### Task 7: Fetch covers in the network task

**Files:** `src/device/network.rs`, `src/device/network/transfer.rs`.

**Interfaces:**
- Consumes: `cover::{fetch_url, decode}`, Task 6 commands, `Purpose::Cover`.
- Produces: `async fn fetch_covers(stack, buffers: &mut Buffers)` called after a successful `synchronize`, before the next job.

- [ ] **Step 1:** In `transfer.rs`, the `Store` sink for `Purpose::Cover` appends into a PSRAM `Vec<u8, &ExternalMemory>` and fails with a limit error past `COVER_MAX_JPEG`.
- [ ] **Step 2:** `fetch_covers`: loop `NextCover(resume)` until `job` and `resume` are both `None`; for each job: `fetch_url`, `transfer`, `decode(&buf, &ExternalMemory)`, then `CoverStart`, 5 × `CoverChunk`, `CoverEnd`. Any error: `log::warn!("cover {show:?}: {error:?}")` and continue with the next show. Bound the loop to the number of subscriptions (≤ 64 iterations) so a storage bug cannot spin.
- [ ] **Step 3:** `just build`, `just lint`, `just frame-check` pass; record the network future size against `NETWORK_FUTURE_BYTES` (80 KiB) and raise it only with a measured reason in the ADR.
- [ ] **Step 4:** Commit `feat(firmware): fetch show covers after each sync (t-265)`.

### Task 8: Show the cover

**Files:** `ui/pod.slint`, `ui/screens/player.slint`, `src/device/library.rs`, `src/pod.rs`, `tools/theo-sim/src/{backend.rs,catalogue.rs,bind.rs}` (+ their tests).

**Interfaces:**
- Consumes: `Command::ReadCover`.
- Produces:
  - `Pod`: `in property <image> now-playing-cover;`.
  - `library::play_show(show: Option<SubscriptionId>)`, `library::cover() -> Option<Arc<Cover>>`, `library::cover_generation() -> u32`, where `pub struct Cover { show: SubscriptionId, pixels: CoverPixels<&'static ExternalMemory> }`.
  - `fn listed_show(id: EpisodeId) -> Option<SubscriptionId>` in `src/pod.rs` (next to `listed_title`).

- [ ] **Step 1:** Contract: add the property with a doc comment (96x96, empty image = no cover); `Cover` takes `in property <image> source`, draws an `Image` (clipped to `Theme.radius-card`) when `source.width > 0`, else the placeholder; both instances bind `Pod.now-playing-cover`. Remove the `// MVP: t-265` marker.
- [ ] **Step 2: Sim, failing test first**: `bind_now_playing_cover_matches_playing_show` (`tools/theo-sim/src/bind_tests.rs`); the fake backend gives each seeded show a deterministic solid-colour 96x96 cover (`Show::cover_rgb: [u8; 3]`). Implement with `SharedPixelBuffer<Rgb8Pixel>` + `Image::from_rgb8`. Run `just sim-static`: the player shows a coloured tile; play a show-2 episode, select show 3 in the Library, return to the player: still show 2's colour.
- [ ] **Step 3: Firmware**: the play callback calls `library::play_show(listed_show(id))`; the mirror task, when `play_show` changed, reads chunks 0..5 with `Command::ReadCover` (5 ms `GAP` between them, as the listing does), publishes `Some(Arc<Cover>)` or `None` and bumps `cover_generation`; `push` in `src/pod.rs` rebuilds the `slint::Image` (RGB565 -> `Rgb8Pixel`) only when the generation moves, and sets an empty image for `None`.
- [ ] **Step 4:** `just fmt`, `check`, `test`, `lint`, `build`, `frame-check` pass.
- [ ] **Step 5:** ADR status to Accepted (board check pending); commit `feat(ui): show the playing show's cover (t-265)`.
- [ ] **Step 6 (user):** flash, sync once, play an episode: the cover appears; reboot offline: it is still there. Then `/review`, squash-merge, close t-265.
