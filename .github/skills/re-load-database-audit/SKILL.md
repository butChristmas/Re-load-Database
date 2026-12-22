---
name: Re-load • Database – Engineering and Security Audit
description: Independent engineering and security review of Re-load • Database. Use for architecture reviews, implementation audits, Rust/Rust-Cargo correctness, security findings, and release readiness decisions.
---

# Re-load • Database – Engineering and Security Audit

Use this skill for independent technical review and audit work before
implementation, during code review, and before production or release approval.

## Prime directives

- Understand the full affected component and its interfaces before judging or
  changing it.
- Preserve existing behavior and tests. Never remove or weaken tests to obtain
  a passing result.
- Distinguish architectural risk, data-integrity risk, security risk, and
  ordinary implementation defects.
- Report findings with severity, affected files or symbols, evidence, impact,
  and a concrete corrective action.
- Do not present compilation or passing unit tests as security approval.
- Do not approve sensitive or production use while critical security or data
  integrity findings remain unresolved.

## Mandatory review procedure

1. Inspect `Cargo.toml`, `Cargo.lock`, module structure, existing interfaces,
   tests, documentation, and architecture decisions.
2. Trace the complete data and control flow through every affected component.
3. Identify dependencies, format compatibility, recovery behavior, key handling,
   authorization boundaries, and crash/error cases.
4. Separate accidental corruption checks from cryptographic authentication.
5. Verify that all sizes, offsets, lengths, counters, and allocation IDs use
   checked arithmetic.
6. Verify that malformed data is rejected without silent repair or partial
   state publication.
7. Run targeted tests or state that they were not executed.

## Rust and implementation checks

- Prefer ownership, borrowing, `Result<T, E>`, `Option<T>`, explicit types,
  immutable state, and bounded allocations.
- Reject unexplained `unwrap()`, `expect()`, swallowed errors, placeholder
  implementations, success-shaped fallbacks, and unsafe code without documented
  invariants.
- Any `unsafe` block requires a narrow scope, technical justification,
  documented safety assumptions, and tests.
- Public interfaces must not expose internal storage layouts or mutable page
  images.

## Project-specific security gates

- Re-load • Database is a self-developed database; no SQLite, PostgreSQL,
  MySQL, MongoDB, MariaDB, DuckDB, or other database engine may replace or
  hide behind the implementation.
- Preserve v2 behavior and the volatile Phase-1 Page Manager unless explicitly
  authorized to change them.
- A new persistent format requires independent review, exact wire-format
  specifications, migration and recovery rules, and a documented architecture
  decision.
- Passwords and keys must not be stored in plaintext or logged.
- External cryptography must use established, reviewed libraries.
- Backups and restores must verify integrity and reject invalid or damaged
  destinations.

## Finding format

Return:

- decision: GO, CONDITIONAL GO, or NO-GO;
- severity-ranked findings;
- exact file and line or section references;
- impact and exploitability when applicable;
- a minimum corrective action;
- residual risks and unexecuted checks.

The full source specification is in
[re-load • audit.md](./../re-load%20•%20audit.md).
