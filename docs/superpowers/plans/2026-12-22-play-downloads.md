# Play to Download, Cloud State Implementation Plan (t-474)

**Goal:** « Lire » on an unread, not-downloaded episode downloads it next and
plays it once downloaded; the list tells an episode off the pod and not
queued (cloud) from one queued for download (⬇ ring) and a downloaded one
(▶ disc).

**Spec (user, 2026-12-22):** the first button always reads « Lire » (no
« Télécharger », reverting that part of t-463); it downloads then plays.
Three list states: downloaded = abysse disc + lagon ▶ (unchanged); queued
for download (in the show's 5-episode window, tapped, or the kept partial)
= dotted ring + ⬇; off the pod and not queued = empty galet ring + cloud.

## Contract (`ui/pod.slint`)

- `DownloadState.remote`: unread, not on the pod and not lined up for
  download (outside its show's window and not asked for). Percent 0.
- `play(id)` on an unread episode that is not downloaded downloads it next
  (as `download` did) and plays it as soon as it is downloaded; a later
  `play` of another episode cancels that. The `download` callback goes.
- `in property <int> play-pending: -1`: the episode `play` waits for; its
  row shows ▶ inside the download ring. Cleared when it starts, is marked
  played, fails, or another `play` comes.

## Steps (one Oku sub-task each)

1. **theo-podcasts `Command::LinedUp(show)`** → `Reply::LinedUp(Vec<EpisodeId,
   LINED_UP>)`: the show's window (`unread_below` from the top, continued
   over `Bounded` up to `MAX_WINDOW_WALKS` = 4 calls), the wanted episodes and
   the kept partial. Bounded: ≤ 4 × `MAX_VISITED` keys. Side-by-side tests.
   Also `Command::EpisodeState(id)` → `Reply::EpisodeState(Option<EpisodeState>)`.
2. **UI** (`pod.slint`, `episode-row.slint`, `episodes.slint`, `common.slint`,
   `alarm-playlist.slint`, `icons.slint`, `tools/ui-icons` cloud icon): remote
   state, Lire for every unread or downloaded row, `Pod.play` then Lecture
   only when downloaded, the pending ▶. Remove `EpisodeCopy.download`.
3. **Simulator**: `Backend::play` on a not-downloaded unread episode wants it
   and remembers it; `tick` plays it once downloaded; `lined_up(id)` mirrors
   step 1; `bind` maps `Queued` off the line-up to `Remote`; push
   `play-pending`. Tests in `backend_tests.rs`, `ui_*_tests.rs`.
4. **Firmware**: `library::list` asks `LinedUp` for the selected show and
   maps `Queued`/`Missing` off it to `Remote`; `library::play_when_ready`
   (atomic pending id + `Action::Download`), checked each library turn with
   `EpisodeState` (Available → ready for `pod.rs`, read/failed/gone → cleared);
   `pod.rs` plays a downloaded row at once, otherwise asks for it, takes the
   ready one in `push`, and pushes `play-pending`.
5. **Docs**: ADR-0067 (amends ADR-0066's « Télécharger »), `docs/design/README.md`
   states, ARCHITECTURE.md of theo-podcasts.

## Verification

`just fmt`, `check`, `test`, `lint`, `build`, `test-catalogue-bounds`,
`frame-check`.
