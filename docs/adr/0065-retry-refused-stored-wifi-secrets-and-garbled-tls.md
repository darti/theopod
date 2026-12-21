# ADR-0065: Retry refused stored Wi-Fi secrets and garbled TLS records

- Status: Accepted
- Date: 2026-12-21
- Related: t-458, t-455, t-278; amends ADR-0051 (wrong-password detection)
  and ADR-0018 (trust failures)

## Context

Two faults left the pod offline until someone acted, where a retry would
have brought it back:

- **Wi-Fi (t-455).** On the board, after 16 forced drops and good joins,
  the 17th join to the home network ended with `FourWayHandshakeTimeout`
  (RSSI -75). ADR-0051 reads reason 15 as a refused passphrase, so the
  session marked the stored network `rejected` and never chose it again:
  the pod scanned every minute for 25+ minutes, seeing the network at
  -48 dBm, and stayed offline until the passphrase was retyped. A busy or
  rate-limiting router answers with the same reason as a wrong passphrase.
- **TLS (t-278).** A handshake that read a garbled record failed with
  `TLS InvalidRecord`; `worker::handshake_error` mapped every non-I/O
  `TlsError` to `Error::Trust`, which parks podcasts (status 7) until the
  trusted time changes: a USB `TIME`, or the RTC's next seed, up to 20 h
  later (ADR-0062).

## Decision

- **A stored secret is rejected after `REFUSALS_BEFORE_REJECT` (3)
  refusals without a join between them.** Below that, a refusal of a
  stored secret ends the attempt as `Unreachable` (shown as « Réseau
  injoignable ») and the next scan tries the network again. Only a join
  resets the count (a forgotten network must join to be stored again): a
  timeout or a missed scan between refusals keeps it, so a wrong
  passphrase at the edge of range still surfaces. One network is counted
  at a time; a refusal of another starts the count again. A typed
  passphrase is unchanged: its refusal is shown at once and marks nothing
  (ADR-0051).
- **Rejections expire after `REJECT_MINUTES` (10).** One timer covers all
  rejected networks: `tick_minute` clears every one of them ten minutes
  after the last rejection, and its
  background scan tries them again. A truly changed passphrase costs three
  refused joins every ten minutes; a router that refused three times in a
  row is retried without anyone typing.
- **Only a refused certificate or signature is `Trust`.**
  `handshake_error` returns `Trust` for `InvalidCertificate`,
  `InvalidCertificateEntry`, `InvalidCertificateRequest`,
  `InvalidSignature` and `InvalidSignatureScheme` (the verifier's
  refusals, a missing or wrong time included, and a server `Finished`
  that decrypts but does not match); every other fault — socket, garbled
  record, decoding, decryption, server alert, local resource — is
  `Network`, retried with the 30 s / 2 min / 10 min / 1 h backoff.
  embedded-tls reports a failed AEAD tag as `CryptoError`, so a garbled
  encrypted record is retried too. A variant added upstream falls to
  `Network` until classified.

## Consequences

- A persistent non-certificate TLS fault (a cipher the server dropped, say)
  now retries hourly instead of parking; the log still names it. So do a
  server alert (`bad_certificate`, `unknown_ca`) and a certificate the
  verifier cannot decode (`DecodeError`), a trust anchor included.
- A truly wrong stored passphrase costs three refused joins every ten
  minutes; a router that locks out after repeated refusals would see them.
- The UI shows « Réseau injoignable » for the first refusals of a stored
  secret, then « Mot de passe incorrect » once rejected.
- Not checked on the board yet: the t-455 forced-drop run
  (`just wifi-wait-watch`) should show the home network rejoined after a
  handshake timeout.

## Rejected

- **Trust a stored secret forever once it has joined.** Rejoining after a
  reboot has no memory of past joins, and a changed router passphrase
  would never surface on the screen.
- **Treat reasons 15 and 204 as `Unreachable` always.** A wrong stored
  passphrase would then never show as one.
