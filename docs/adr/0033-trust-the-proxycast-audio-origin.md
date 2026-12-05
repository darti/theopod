# ADR-0033: Trust the proxycast audio origin

- Status: Accepted; amends ADR-0016 and ADR-0018 (permitted authorities)
- Date: 2026-12-05
- Related: t-222, t-110, ADR-0016 (trust roots), ADR-0018 (connection
  policy), ADR-0007 (regression tests)

## Context

ADR-0016 and ADR-0018 permit two audio authorities: `rss-rf.aerion.me`
(`/audio/`, GTS Root R4) and `media.radiofrance-podcast.net` (ISRG Root X1).
Some Radio France enclosures use `https://proxycast.radiofrance.fr/<uuid>/<file>`,
which answers `302` to `media.radiofrance-podcast.net/podcast09/...`. The
policy refused the first URL (`Authority`). The firmware logged only
"Protocol at redirect policy", reserved the download on every attempt, and
counted the refusal as a failure, so the backoff (30 s up to 1 h,
`src/device/network.rs`) also delayed the healthy episodes behind it.

Observed on 2026-12-05 with `openssl s_client -showcerts`: proxycast
(`*.radiofrance.fr`) and the media host serve the same chain, leaf ← Let's
Encrypt YR1 ← ISRG Root YR ← ISRG Root X1, and both negotiate TLS 1.3
`TLS_AES_128_GCM_SHA256`; the chain verifies against the bundled
`isrgrootx1.der`.

## Decision

- `network_policy::endpoint` accepts `proxycast.radiofrance.fr` for
  `Purpose::Audio` only, for paths of the `/<id>/<file>` shape, pinned to ISRG
  Root X1. It never authorizes a feed; every redirect hop is checked again.
- `worker::download_one` checks the policy before `DownloadStart`. A refused
  enclosure is reported through `DownloadIo::refused` and skipped within the
  same pass: no storage reservation, no transfer, no backoff. It is checked
  again on the next pass (once per pass, no network work), so a later policy
  change picks it up without a catalogue state.
- Refusal logs name the reason (`Authority`, `Url`, `Redirect`, `Limit`), the
  stage and only the URL's host (`network_policy::log_host`), never its path.
- A refusal at a redirect hop still fails the transfer as `Protocol` with the
  ordinary backoff: the policy cannot know the target before the request.

## Consequences

- proxycast enclosures download through their redirect, with the usual
  hostname, chain, hop and loop checks on every hop.
- An enclosure on an unknown host no longer delays other downloads; the log
  names its host, and adding it remains an explicit policy change with its
  own root.
