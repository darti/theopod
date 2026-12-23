# ADR-0071: Trust an unchanged first page between full walks

- Status: Accepted; board check pending
- Date: 2026-12-23
- Related: t-487; amends ADR-0017 (paginated histories always unconditional)
  and ADR-0045 (covers after the sync); keeps ADR-0031

## Context

ADR-0017 fetched every paginated history unconditionally: an unchanged
first page does not prove the older pages unchanged. On the board each full
sync then downloaded every page of every show, every six hours. With three
shows (1, 17 and 10 pages of 400 to 600 KB) a sync took about two minutes,
and the covers, fetched only after it (ADR-0045), waited that long: a show
followed earlier played for two minutes without its cover.

`rss-rf.aerion.me` sends an ETag and answers `If-None-Match` with 304. A
new episode lands on the first page, so its ETag changes; an edit or a
removal deep in the history may not.

## Decision

- **A sync has a depth** (`sync::Depth`), given with `Command::SyncStart`.
  At `Full` a paginated history is fetched unconditionally, as before. At
  `FirstPage` every history asks for its first page conditionally; a 304
  ends the show without touching the catalogue, and a 200 walks every page.
- **The first sync after boot is `Full`, then one every 24 hours.** The
  others, every six hours or on request, are `FirstPage`. The 24-hour
  deadline moves only after a full sync succeeds. A just-followed show's
  first walk is always `Full` (ADR-0068).
- **Tombstones still need a complete walk** (ADR-0031): a 304 sweeps
  nothing, a 200 walks and sweeps as before.
- **Covers are fetched before each sync as well as after it.** The
  pass before it serves the covers the previous sync named; a show
  followed meanwhile gets its cover after its own first walk. A pass with
  nothing missing makes no request; a retried sync repeats its pass.

## Consequences

- An unchanged six-hourly sync costs one small 304 per show instead of
  every history page.
- A change to an older page that leaves the first page identical waits for
  the next full walk, at most 24 hours (or a reboot).
- A cover failure logs the URL fetched, so a refused URL can be
  reproduced.
