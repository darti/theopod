# ADR-0038: Name the fault that takes podcasts offline

- Status: Accepted
- Date: 2026-12-06
- Related: t-246, t-247 (follow-up), ADR-0020 (raw units, per-scope failures), ADR-0022
  (redb catalogue), ADR-0023 (storage core), ADR-0030 (catalogue cap)

## Context

A board run (t-246) downloaded 399 episodes (1221 MB) and then logged only
`podcasts offline until reboot: Some(Io)` followed by `podcasts network
stopped: Storage`. The logs stayed online, so the bus was not poisoned:
the podcast runtime returned `runtime::Error::Storage`, which the SD owner
maps to `Io`. The failure came after `download Complete`, in `NextJob` or
`DownloadStart`, but nothing said which operation failed or why.

Ruled out from the code and the host:

- media units exhausted: the card holds ~59,000 1 MiB units, a full unit
  table is `UnitError::Full`, which is not fatal and only delays the
  download (`WaitingForSpace`);
- the redb region filling up: a host replay of 2111 episodes and 400
  downloads keeps the database file at 3.5 MB of the 64 MiB region;
- a card error, or an operation finishing past the hard deadline:
  `CardIo::finish` (`src/device/sd_card_io.rs`) then disables the card,
  and with it the logs;
- the caller's 2.5 s timeout: it also poisons the bus and takes the logs
  offline.

What remains is a catalogue commit or read, or a media sector access,
refused by `CardIo::ensure_live` because the request had passed its soft
deadline (deadline − 20 ms). That returns `Io` without disabling the card,
and redb or the unit store turns it into a fatal storage error. A
request outrunning its 1 s budget, e.g. during a long card write stall
after 1.2 GB of writes, fits; it is the leading hypothesis, not proven.

## Decision

- `runtime::Error::Storage` carries a `Fault`: `Catalogue(catalogue::Error)`,
  `Media(MediaFault)` (`Device`, `Catalogue`, `Alloc`, `Disabled`,
  `Other`), or `Disabled` when an earlier failure already disabled the
  runtime. `MediaStore::fault` classifies a fatal media error.
- The SD owner logs `podcasts: <Command> failed: <fault> after <ms> of
  <budget> ms`, adding `, card access refused at the deadline` when
  `CardIo` refused a sector access during the request because the soft
  deadline had passed, before the existing offline warning. A request that
  reaches the owner already past its deadline is logged with its lateness.
- The faults carry no sector error detail: `CardIo` returns `Io` for every
  failure, and the refusal mark is what separates a deadline overrun
  from a card error. `catalogue::Error::Storage` likewise stays one
  variant (redb `Io`, `PreviousIo` and `DatabaseClosed`).
- A storage fault still takes podcasts offline until reboot. After a
  failed commit the runtime's RAM state (session, temp unit, resume
  offer) may disagree with the card, and reopening the podcast scope
  needs the regions that only the mount holds.
- Revisit trigger: if a board log shows `card access refused at the
  deadline`, t-247 makes a soft-deadline overrun recoverable (reopen or
  resync the podcast scope) instead of fatal until reboot.

## Consequences

- The log names the failing command, the layer and the elapsed time, so
  the next occurrence is diagnosable without a debugger.
- No behaviour change: the same failures still disable the runtime; only
  log lines are added.
- The log line is device code with no host test; the fault mapping it
  prints is covered by `runtime_fault_tests.rs`.
- t-246 stays open until a board run shows the new line.
