# Search a show and follow it from the pod (t-343)

## Intent

Paramètres › « Ajouter une émission » is disabled (`MVP: t-343`): shows are
only followed from the computer (serial `FOLLOW <feed>`). Théo must find a
Radio France show by name on the pod and add it to his Library himself; its
episodes then sync like any other show. Due by 2026-12-24.

## Goals, non-goals, anti-goals

- Goal: type a name, see the matching shows, tap one to follow it; several
  shows can be added in one visit.
- Non-goal (t-431): other search sources, non Radio France feeds, covers in
  the results, a parental gate (Théo may follow any show found).
- Anti-goal: the UI loop waiting on the network (ADR-0009); a search
  breaking a download for good (it may cut one, which resumes, ADR-0029);
  any new host or root outside the pinned policy.

## Constraints

- The pod follows only `https://rss-rf.aerion.me/rss/<uuid>` feeds
  (`FeedUrl::parse`), and talks only to pinned hosts (`network_policy`).
- `rss-rf.aerion.me` exposes `GET /search/?query=<percent-encoded>`
  (undocumented, used by its home page; checked 2026-12-19): a JSON array
  of at most 20 `{"title", "imgUrl", "rssUrl"}`, about 4 KB, `[]` when
  nothing matches; `/search?q=` answers 307 to `/search/?q=`. It folds
  case and accents (`ete avec` finds « Un été avec », `LES ODYSSEES` « Les
  Odyssées »), so the ASCII keyboard is enough. Same host,
  same GTS R4 chain as the feeds. A third party's service: it may change or
  disappear (recorded in the ADR).
- No JSON dependency in the firmware today.

## Approaches

- **Live search, text results (picked).** The network task fetches the
  search endpoint and hands the parsed rows to the UI; rows are titles only.
  Reuses the transfer stack, the keyboard and the follow path.
- Same with covers in the results: up to 20 JPEG downloads and decodes per
  search; too much risk for the deadline.
- Offline index of every show on the card: works without the network but
  goes stale and needs provisioning, and following needs the network anyway.

## Design

### Source and parsing (`crates/theo-podcasts`, host-tested)

- New module `search`: builds the request URL from the query (trimmed,
  1..=64 bytes of UTF-8, percent-encoded: unreserved ASCII kept, everything
  else `%XX`), and parses a response body into at most 20 results
  `{ title, feed }`.
- Parsing: the body is a JSON array of objects; only `title` and `rssUrl`
  are read, other keys skipped. String escapes (`\"`, `\\`, `\/`, `\uXXXX`
  including surrogate pairs) are decoded. A result whose `rssUrl` fails
  `FeedUrl::parse` (or has a page) is dropped; its title goes through the
  existing feed-title sanitising (t-282) and is truncated like show titles
  (`SHOW_TITLE_BYTES`); an empty title drops the result. Duplicate feeds
  keep the first. A malformed body or one over 16 KB is an error, not a
  partial list. Hand-written parser or `serde-json-core`: builder's call
  (a new dependency needs `just audit`).
- `network_policy`: new `Purpose::Search`; `(Search, "rss-rf.aerion.me")`
  accepted only for paths starting `/search/?query=`, root GTS R4. No
  redirect leaves that host and purpose.

### Network task (`src/device/network/`)

- A search is sent on « Rechercher » only, never as you type. The query is
  queued from the UI callback, never awaited by it (latest wins; a newer
  query replaces a pending one). It wakes the task.
- The task serves it between job steps; a running job is cut the way radio
  actions cut it (`job::abort_job`), and the job loop picks the download up
  again after the search (ADR-0029). The search uses the task's existing
  TLS/TCP `Buffers`, so it cannot run beside a job.
- The body is read into a PSRAM buffer reserved on demand, like
  `buffers.cover` (at most 16 KB), parsed, then the followed flag of each
  row is set by walking the catalogue's subscriptions with the existing
  `Command::Subscription` cursor (match on the show UUID). No subscription
  cap exists; repeated `network::sync()` triggers already coalesce.
- Queries are not secret: logged at `info`.
- The whole search is bounded (20 s); without Wi-Fi, a trusted time or a
  card it fails at once with the matching reason.
- The result (state, rows, request id) is published as a copy the 250 ms UI
  tick reads, like `wifi::view()`.

### Following

- Tapping a row calls the existing `podcasts::follow(feed)` (stores the
  subscription, then triggers a sync); spawned, never awaited by the UI.
  `Catalogue::follow` is idempotent, so a double tap is harmless.
- The row then shows « Suivie »; the show joins the Library through the
  existing listing path. On failure, a short notice « Impossible d'ajouter
  l'émission » and the row stays followable.

### Contract (`ui/pod.slint`, ADR-0034)

- `export enum SearchState { idle, searching, done, offline, failed }`
- `export struct SearchResult { title: string, feed: string, followed: bool }`
- `in property <SearchState> search-state`, `in property <[SearchResult]>
  search-results`, `callback search(string)`, `callback follow-show(string)`.
- The firmware binding lives in a new `src/search_ui.rs` (like
  `wifi_ui.rs`); theo-sim gets a fake with canned results, an empty answer,
  offline and failure scenarios.

### Screen (`ui/screens/`, design system in `docs/design/README.md`)

- « Ajouter une émission » is enabled and opens the search screen, pushed
  above Paramètres like the Wi-Fi screen, with the same BOOT/PWR
  conventions (BOOT = the keyboard's ✓ = « Rechercher », PWR = back). The
  keyboard (ADR-0056) is used with `secret: false`, `max-length: 64`, `ready`
  when the trimmed query is not empty; no 60 s clear.
- Titles use the existing row title style; accents are covered like the
  Library's show titles (same sanitising, same fonts).
- `searching`: the field stays, a loading line « Recherche… ».
- `done`: up to 20 rows, title (two lines max) and on the right « Ajouter »
  (plus icon) or « Suivie » (dimmed, not tappable). No rows: « Aucune
  émission trouvée ».
- `offline`: « Pas de Wi-Fi : connecte le pod dans Paramètres › Wi-Fi »
  (text only, no jump between screens).
  `failed`: « La recherche n'a pas abouti » with « Réessayer ».
- Back returns to Paramètres; the last query and results are kept until the
  screen is left.

### Records

- ADR (next free number, after t-396's 0057): the search source, its risk,
  the `Search` purpose in the policy, and that a search cuts a job.
- Serial `SEARCH <query>` for bench checks: logs the parsed rows.

## Left to the builder

- Hand-written JSON parser versus `serde-json-core`.
- Exact layout values, within `ui/theme.slint` and the design spec.
- How the request queue and published view are typed (mirroring
  `network::wifi` is expected).
