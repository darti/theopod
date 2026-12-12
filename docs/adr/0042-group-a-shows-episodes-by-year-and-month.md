# ADR-0042: Group a show's episodes by year and month

- Status: Accepted; amended by ADR-0044 (badge colour); amends ADR-0041 (show index), ADR-0034 (contract),
  ADR-0039 (PWR skips single-entry levels)
- Date: 2026-12-11
- Related: t-286, ADR-0041 (show index), ADR-0040 (catalogue mirror),
  ADR-0022 (bounded requests), ADR-0039 (BOOT and PWR)

## Context

A show can hold thousands of episodes (3,418 for one show on the board), and
the Épisodes screen listed only its newest 50 in one scrolling list: older
episodes were out of reach, and the list was hard to scroll with two
buttons. Episodes carry a publication date (or none).

## Decision

- **Navigation.** A show opens on its years, a year on its months, a month
  on its episodes (UTC months; the undated episodes are year 0, month 0,
  "Sans date", listed last). Each year and month row shows its unplayed
  count as a lagon badge (corail since ADR-0044), or a galet check at 0. A level with a single
  entry is skipped both ways: the backend selects it, and PWR goes back past
  it. Each level is its own screen of 80 px rows, like the Library.
- **Contract** (`ui/pod.slint`). `years` and `months` (`Period { year,
  month, episodes, unplayed }`, newest first), `selected-year` and
  `selected-month` (-1 none; the backend sets a single entry), and the
  callbacks `select-year(int)` and `select-month(int)` (-1 clears).
  Choosing a show clears the year; choosing a year clears the month.
  `episodes` lists the selected month only.
- **Index (schema 6).** `SHOW_INDEX` ("show_index") replaces schema 5's
  `show_episodes`: same key `(subscription, dated, date, id)`, value 1 when
  the episode is not marked read, else 0. Every episode write keeps the flag
  current in the same transaction.
- **Periods counted at read time.** `Command::Periods { show, before }`
  scans the show's keys newest first and aggregates runs of one month. A
  page stops after `PERIOD_KEYS` (2,048) keys or `PERIOD_ROWS` (96) months
  and returns a cursor; a month cut between pages is merged by the caller
  (`listing::Periods::add`). The mirror reads at most 8 pages per refresh
  (warning past it), then the selected month's episodes through
  `ShowEpisodes { show, period, before }`, bounded to that month's key range.
- **Migration.** Opening a schema 5 card keeps its old index as
  `LEGACY_SHOW_EPISODES` (deleting it at once cost 600 commands) and sets
  the schema to 6 with an empty `SHOW_INDEX`. `IndexShows` then drains the
  old table in steps of 256 keys, then rebuilds the index like ADR-0041's
  backfill, which reads every episode record again (the read flags), so
  the first boot on a populated card lists nothing for minutes. Listings
  refuse with `InvalidState` until it completes.
- **Measured** (5,000 episodes, cold cache, `just test-catalogue-bounds`;
  budget 500 sector commands): schema 5 open 200, schema 4 open 192, worst
  backfill or drain step about 436, period pages of a single show of 5,000
  episodes 224, 232 and 112, periods of 50 shows 56, a month's page 40.

## Alternatives

- **Stored per-month counters** (a `(show, year, month)` table): reads in
  one small range, but every create, mark, republication and prune must
  move counts between months, and drift needs a rebuild. Counting keys reads
  at most three pages for the largest show and cannot drift.
- **One query for all periods:** 520 commands for a show of 5,000 episodes,
  past a request's budget.
- **Years and months on one screen** (expanding rows): fewer screens but a
  second focus level per row, awkward with BOOT and PWR.
- **Paging the flat list** ("50 older"): keeps every episode reachable but
  not findable by date.

## Consequences

- The migration is one way: firmware before this one refuses a schema 6
  catalogue (`Schema`); only re-provisioning (which erases the card) makes
  the card usable by it again.
- A show of more than 8 period pages (over 16,000 episodes or 768 months)
  lists only its newest ones; the scale target is 5,000 episodes. Such a
  partial listing selects no single year or month on the UI's behalf, but
  PWR may still skip a level that lists one entry only because of the cut.
  `years` has 32 slots (`MAX_YEARS`): the newest 31 dated years, then
  "Sans date".
- A month lists its newest 50 episodes (`MAX_LISTED`), "Sans date"
  included; paging within a month is t-299.
- A single year or month the backend selected stays selected (the UI
  re-asks for it), so a later listing keeps the level skipped.
- The mirror's `Library` grew by the years and months; it is boxed so the
  mirror task's stack does not grow (frame-check).
- Board check pending (t-301): the drain and rebuild on the 3,418-episode
  card, and the navigation with BOOT and PWR. Months are UTC (local time:
  t-300).
