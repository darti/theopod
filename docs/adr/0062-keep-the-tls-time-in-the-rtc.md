# ADR-0062: Keep the TLS time in the RTC

- Status: Accepted; board check passed 2026-12-20
- Date: 2026-12-20
- Related: t-444, t-343 (seen on the board), t-239 (NTP); amends
  ADR-0018 (time trust) and ADR-0035 (RTC kept out of TLS); keeps
  ADR-0005 (one runtime owner per I2C device), ADR-0009 (bounded waits)

## Context

TLS needs a trusted time to check certificates. ADR-0018 takes it only
from the USB `TIME` command, after every boot, for 24 h. ADR-0035 writes
the same USB time into the PCF85063A for the alarm, but kept the RTC out
of TLS.

On the board (2026-12-19), after a reboot with no computer attached, the
pod had no trusted time: the catalogue never synced and every show search
failed at once with « la recherche n'a pas abouti ». A pod given as a
present is not plugged into a computer every day, so sync and search would
not work at all.

The PCF85063A runs on the AXP2101 RTCLDO, which stays on while the PMIC
is off and the battery holds; its `OS` flag reports a lost time (ADR-0035).
In the main firmware, nothing wrote the RTC yet.

## Decision

- A USB `TIME` seeds the TLS time and then writes the PCF85063A
  (`src/device/rtc.rs`), clearing `OS`. Nothing else in the main firmware
  writes it; it is never set from the network, a card or a build date.
  The USB time is trusted even if the write fails; the RTC then does not
  seed again until a write succeeds, so its older time never replaces it.
  If writes keep failing, the TLS time expires 24 h after the last `TIME`,
  as before this decision.
- One task, the RTC owner, makes every `network::trusted_time` call, USB
  or RTC, so an RTC read never overtakes a newer USB time.
- At boot, before the network starts, a running clock with `OS` clear and
  a time from 2024 on (the floor of the `TIME` command) seeds the TLS time
  (`network::trusted_time`), as a USB `TIME` would. A lost, unreadable or
  earlier time seeds nothing: the pod waits for a USB `TIME`, as before.
- Each seed still lasts 24 h of uptime. The RTC owner checks every hour and
  seeds again from the RTC once the last seed is 20 h old, so a pod that
  stays on keeps a trusted time. Like any seed, it also wakes a catalogue
  waiting on a trust failure: one retry every 20 h.
- One task owns the RTC at run time (ADR-0005); every access is bounded
  by 500 ms (ADR-0009).

## Consequences

- After one USB `TIME`, the pod syncs and searches on its own across
  reboots and deep sleeps, as long as the battery keeps the RTC running.
- The RTC time is as trusted as the USB command that set it: anyone with
  USB access could already set the TLS time (ADR-0018). An attacker would
  need USB access, or to write the RTC over I2C inside the case.
- Drift: the crystal drifts a few seconds a month; certificate validity
  is checked to the day, so this does not matter.
- A battery run flat stops the oscillator: `OS` is set and the pod needs a
  USB `TIME` again. The bench recipe `pmic-probe set-rtc` also writes the
  RTC, from the host's clock.
- NTP (t-239) stays out of TLS.
- Board check: send `TIME`, reboot without USB data (power off, then on
  battery or a charger), check `rtc: trusted time … from the clock`, a sync
  and a search.

## Board check (2026-12-20)

After one USB `TIME` (`rtc: clock set to 1797764483`), a hardware power-off
(PWR held past OFFLEVEL) and a power-on with no `TIME`, the pod logged
`rtc: trusted time 1797766317 from the clock`, then synced and searched.
