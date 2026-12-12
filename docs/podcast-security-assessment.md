# Podcast transport security assessment (t-110)

Date: 2026-11-01. Status: two scoped advisory exceptions explicitly authorized by the user on 2026-11-01;
one remains since t-314 (2026-12-12).

The dependency audit reported two vulnerabilities in the selected transport
dependency graph. The remaining authorized exception is configured in deny.toml and .cargo/audit.toml. This is a reachability assessment of the current
configuration, not a claim that the upstream crates are fixed.

## RUSTSEC-2026-0387: crypto-bigint 0.5.5

[The RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0387.html)
describes timing variability involving secret integers; the patched version is
0.7.6 or newer. The selected reqwless 0.14 HTTP parser unconditionally depends
on p256 0.13 and crypto-bigint 0.5.5. Its TLS client and p256 signing imports
are behind its `embedded-tls` feature, which Theo disables with
`default-features = false`. Theo uses its low-level HTTP request/response
interfaces over a separate verified TLS connection. Its actual elliptic-curve
provider is the pinned embassy crypto driver, using the newer dependency line.

Source checks: reqwless 0.14 `src/client.rs` gates its p256 signing import and
TLS client on `feature = "embedded-tls"`; root Cargo.toml disables that feature.
The complete Xtensa dependency tree confirms this is the only path to crypto-bigint 0.5.5.
A future enablement of reqwless's TLS feature or another use of the vulnerable
arithmetic on secret values invalidates this assessment.

## RUSTSEC-2023-0071: rsa 0.9.10 (resolved, t-314)

Resolved on 2026-12-12 by moving to embedded-tls
`cf5f25f13a31ffcd40904def44b942c1b6c9425b`, which uses rsa 0.10. The advisory
lists `>= 0.10.0` as patched, so it no longer matches the dependency graph, and its exception was removed from
deny.toml and .cargo/audit.toml.

## Authorized audit treatment

Allow only RUSTSEC-2026-0387 in cargo-deny and cargo-audit, with reasons
linking this file and the conditions above. Keep all other vulnerability,
license and source checks enabled. Reassess on a dependency/feature change or
before 2026-12-01. The exceptions do not disable certificate-chain, hostname,
signature or date verification. Any future use outside these conditions requires a new assessment; the upstream
vulnerabilities remain unfixed.

The additional 0BSD license used by the selected networking dependencies is a
permissive license, consistent with this project's permissive dependency policy;
allowing it does not suppress security advisories.
