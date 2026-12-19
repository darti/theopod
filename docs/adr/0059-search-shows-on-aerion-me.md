# ADR-0059: Search shows on aerion.me

- Status: Accepted; board check pending
- Date: 2026-12-19
- Related: t-343 (fallback source in t-431); ADR-0016 (strict TLS adapter),
  ADR-0029 (job cut and resume), ADR-0034 (UI contract), ADR-0045 (covers
  in the network task), ADR-0052 (unfollow), ADR-0056 (keyboard)

## Context

A show could only be followed over USB serial (`FOLLOW <feed>`). Théo
must find a show from the pod: type a few words in Paramètres › Ajouter
une émission, see the matching shows and follow one. The feeds the pod
reads already come from `rss-rf.aerion.me`, a third-party mirror of the
Radio France catalogue. It also answers `GET /search/?query=<words>` with
a JSON array of `{"title", "imgUrl", "rssUrl"}`. Radio France publishes
no search API the pod can reach under its TLS policy.

The network task owns one set of TLS/TCP buffers (64 KB in PSRAM) and
runs one catalogue job at a time: a sync, the covers or a download, which
can last minutes. esp-radio serves one operation at a time.

## Decision

- **Source: `https://rss-rf.aerion.me/search/?query=`.** The trimmed
  query (1 to 64 bytes) is percent-encoded (`theo_podcasts::search::
  query_url`). The answer is read by a bounded byte-level parser: at most
  16 KB, at most 20 shows, each with a displayable title and a bare feed
  URL the catalogue accepts (`FeedUrl`), each feed once. Anything else
  is refused as a failed search.
- **A `Search` purpose in the network policy.** It is pinned to
  `rss-rf.aerion.me`, path `/search/?query=`, root GTS R4, like the
  feeds. No redirect leaves that host.
- **Undocumented third-party endpoint.** The endpoint is neither
  documented nor promised. If it changes or goes away, the search fails
  (« La recherche n'a pas abouti ») and nothing else breaks: following
  by serial and the feeds themselves do not depend on it. A fallback
  source is tracked in t-431.
- **A search cuts the running job.** `network::search::request` stores
  the query (latest wins) and raises a flag under one lock, then wakes
  the task. Every bounded network wait of a job (DNS, connect, TLS
  handshake, request, flush, response head, each body read) selects on
  `job::aborted`, which resolves while a query waits, so it fails as
  `Error::Network`. The storage requests a job makes on the SD owner
  are not cut: a job waits for the one in flight to end. What the cut
  costs depends on the job:
  - a download is aborted as usual (ADR-0029): its partial is kept
    only when the cut falls in the body (or before the response of a
    resume) of a response with a strong validator, under `MAX_RESUMES`
    (5) resumes; otherwise the next attempt restarts from zero;
  - a sync is retried from its first subscription;
  - a cut during the cover pass ends the pass like a transport error;
    the remaining covers wait for the next sync.
  The job loop **skips the backoff** only for this cut, an
  `Error::Network` with a query waiting: the failure counter is left as
  is and the loop goes straight to the search, then runs the job again.
  Any other error keeps its backoff (`Retry-After`, the TLS trust wait).
  A search that arrives during a backoff is served at once, then the
  rest of the backoff runs. A newer query cuts an older search the same
  way; the older one's answer is then ignored by its ticket.
- **Served between jobs, in the job's buffers.** At the top of the job
  loop, after the readiness check, a waiting query is served. The body
  goes into the cover buffer, reserved for the search (16 KB) and freed
  after it, as for covers. The whole transfer is bounded to 20 s, by a
  plain timeout rather than another async layer, so the network future
  keeps its size; a search transfer makes no storage request, so the
  timeout may drop it anywhere. The search holds the job marker, so a
  radio action waits for it like for a job.
- **Followed shows are marked from the catalogue.** After parsing, the
  task walks the subscriptions (`Command::Subscription`) and marks each
  hit whose show UUID one of them follows. The answer is boxed at once,
  so its 8 KB of hits never live in the network future.
- **Not ready, refused at once.** Without DHCP the answer is `Offline`.
  Without a trusted time, a card, or with the TLS trust rejected, it is
  `Failed`. The screen does not wait out its 30 s bound.
- **Following is queued, never awaited.** « Ajouter » queues
  `library::Action::Follow(feed)`. The library task runs the existing
  `podcasts::follow`, which stores the subscription and triggers a sync.
  The outcome comes back to the 250 ms UI tick: the row turns « Suivie »
  or `follow-failed` is raised.
- **Queries are logged at `info`.** They are not secret.
- **No parental gate.** The pod belongs to a child; every show on the
  mirror is a Radio France show, and following one only adds it to the
  Library.
- **Bench command.** Serial `SEARCH <query>` sends a query like the
  screen and logs each row (`title — feed`, followed or not).

## Consequences

- A download or a sync stops for a few seconds per search. A download
  resumes from its partial when it kept one (strong validator, under
  five resumes), else restarts from zero; a sync starts over; covers not
  yet fetched wait for the next sync. Repeated searches can delay a job
  for as long as they last; each one is bounded to 20 s. A search does
  not shorten a server-asked or trust backoff.
- The pod depends on a third party for search only. Its failure shows as
  a failed search.
- The network future is unchanged in size (measured: `serve` stays at
  64.5 KB of its 80 KB bound). The answer builders are `#[inline(never)]`:
  inlined, their 8 KB temporaries pushed the network task's deepest stack
  chain over its frame-check bound (79.5 KB of 71.9 KB); now 69.8 KB.
- Not yet checked on the board: a search during a download, its rows
  logged, the download resuming.
