# Show covers on the player screen (t-265)

## Problem

The Lecture screen draws a placeholder (`Cover` in `ui/screens/player.slint`,
`// MVP: t-265`): the `Pod` contract has no image, the feed parser ignores the
artwork and nothing downloads it.

## Facts (checked 2026-12-11)

- Every Radio France feed (served by `rss-rf.aerion.me`) carries a channel
  `<itunes:image href="https://api.radiofrance.fr/v1/services/embed/image/<uuid>?preset=568x568"/>`.
  Live feeds (checked on the board, 2026-12-12) carry
  `https://api.radiofrance.fr/sapik/images/<uuid>/568x568?webp=false`
  instead, answered with the JPEG directly; `200x200` works there too.
  On the board the same URL answered 400 on two runs, then 200 (cause not
  found: the request bytes match a host replay that answers 200); a refused
  cover is retried at the next sync.
- The `preset` accepts `568x568` and `200x200` (not `96x96` or `100x100`:
  HTTP 400). It answers a 301 to
  `https://www.radiofrance.fr/s3/cruiser-production-eu3/<yyyy>/<mm>/<uuid>/<preset>_<name>.jpg`.
- The images are **progressive** JPEG, 3 components: 200x200 is about 6 KB,
  568x568 about 30 KB.
- Both hosts chain to ISRG Root X1 (Let's Encrypt YR1, RSA leaf), the root
  already pinned for `proxycast.radiofrance.fr`.

## Requirements

1. The player shows the cover of the show it is playing, at `Theme.cover-size`
   (96x96), and the existing placeholder when there is no cover.
2. Covers persist on the SD card: an offline boot shows the covers already
   fetched.
3. A cover is fetched once per artwork URL; a changed URL replaces it.
4. A missing, unreachable, oversized or undecodable cover never fails a sync,
   a download or the UI: the show keeps the placeholder and the fetch is
   retried on the next sync cycle.
5. No unbounded wait in the UI loop (ADR-0009); storage reads stay bounded
   `runtime::Command`s (ADR-0022, ADR-0040).
6. The simulator shows covers too.

## Design

- **Parse.** The streaming parser keeps the channel's `itunes:image href`
  (first one wins, at most 256 bytes; longer is dropped, not an error).
  Episode-level images and RSS `<image><url>` are ignored (YAGNI: every feed
  we follow has `itunes:image`).
- **Checkpoint v3.** The SYNC checkpoint gains `cover: String<256>`. The
  `titled` flag becomes `current` (the record has every channel field of the
  current layout); v1 and v2 records decode as not current, so their next sync
  is unconditional once and the cover URL arrives (same mechanism as ADR-0040).
- **Fetch.** After each sync pass, the network task asks the storage owner
  for the next show whose checkpoint cover differs from the stored one,
  rewrites `preset=568x568` (or a `sapik` URL's `/568x568?`) to 200x200,
  downloads it with a new `Purpose::Cover` (hosts `api.radiofrance.fr` for
  `/v1/services/embed/image/` and `/sapik/images/`, and `www.radiofrance.fr` for `/s3/`, root ISRG X1) into a PSRAM buffer
  capped at 64 KiB.
- **Decode.** `zune-jpeg` (no_std + alloc, progressive support) decodes it to
  RGB, refusing images larger than 320x320 (ADR-0045); a box filter scales it to 96x96
  RGB565 (18,432 bytes). Decoding runs in the network task between jobs, never
  during an audio download.
- **Store.** Two catalogue tables created by the first write (no schema bump,
  as `PLAYBACK`, t-199): `COVER_PIXELS (subscription, chunk) -> bytes`
  (5 chunks of at most 4,096 bytes) and `COVER_SOURCES subscription -> url`.
  The source row is the commit marker: it is removed before the first chunk
  and written after the last, so a torn write reads as "no cover".
- **Show.** The play callback records the show of the episode it starts. The
  catalogue mirror reads that show's cover (5 bounded round trips) when it
  changes and publishes it like the snapshot; `src/pod.rs` turns it into a
  `slint::Image` when its generation moves. `Pod` gains
  `in property <image> now-playing-cover`; `Cover` draws it when its width is
  not zero.
