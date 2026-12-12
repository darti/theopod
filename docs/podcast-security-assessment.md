# Podcast transport security assessment (t-110)

Date: 2026-11-01. Status: the two scoped advisory exceptions authorized by the
user on 2026-11-01 were both resolved by upgrades (t-314 and t-317, 2026-12-12).

The dependency audit reported two vulnerabilities in the selected transport
dependency graph. This file records why each was accepted and how it was
resolved.

## RUSTSEC-2026-0387: crypto-bigint 0.5.5 (resolved, t-317)

[The RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0387.html)
describes timing variability involving secret integers. reqwless 0.14.0
depended on p256 0.13 and crypto-bigint 0.5.5 unconditionally, although Theo
disables its TLS client. Resolved on 2026-12-12 by pinning reqwless to the
unreleased upstream `29fb47fb1f6e0e79699d3782b95168c07edd751c` (0.14.1), where
p256 is only a dependency of the disabled `embedded-tls` feature. crypto-bigint
0.5.5 left the dependency graph, and the exception was removed from deny.toml
and .cargo/audit.toml. Move back to a crates.io release once 0.14.1 or later
is published.

## RUSTSEC-2023-0071: rsa 0.9.10 (resolved, t-314)

Resolved on 2026-12-12 by moving to embedded-tls
`cf5f25f13a31ffcd40904def44b942c1b6c9425b`, which uses rsa 0.10. The advisory
lists `>= 0.10.0` as patched, so it no longer matches the dependency graph, and its exception was removed from
deny.toml and .cargo/audit.toml.

## Audit treatment

No advisory exception remains for the transport graph. Keep all vulnerability,
license and source checks enabled; any new exception requires a new
assessment and explicit approval.

The additional 0BSD license used by the selected networking dependencies is a
permissive license, consistent with this project's permissive dependency policy;
allowing it does not suppress security advisories.
