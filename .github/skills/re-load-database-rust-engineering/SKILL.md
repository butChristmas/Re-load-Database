---
name: Re-load • Database – Rust Engineering
description: Rust implementation engineering for Re-load • Database. Use for safe modular implementation, storage and engine work, checked data structures, error handling, tests, and documentation updates.
---

# Re-load • Database – Rust Engineering

Use this skill for Rust implementation work in Re-load • Database. Follow
approved architecture decisions and preserve existing v2 and Phase-1 behavior
unless the task explicitly approves a separate change.

## Development order

1. Understand requirements and acceptance criteria.
2. Inspect the full current implementation and relevant tests/docs.
3. Identify affected interfaces and dependencies.
4. Produce or follow an architecture decision.
5. Implement in narrow, reviewable steps.
6. Add focused tests and update directly related documentation.
7. Run formatting, check, tests, Clippy, build, and documentation as appropriate.
8. Report implemented behavior and explicitly state open risks.

## Rust standards

- Prefer idiomatic ownership and borrowing.
- Use `Result<T, E>` for fallible operations and `Option<T>` for optional values.
- Use explicit, named types and checked conversions for IDs, offsets, lengths,
  counters, and capacities.
- Keep functions and modules small and responsibilities separate.
- Validate all external input and on-disk values before allocation or use.
- Reject integer overflow, invalid ranges, damaged structures, duplicate IDs,
  stale references, and incomplete operations.
- Avoid unexplained `unwrap()`, `expect()`, swallowed errors, uncontrolled
  panics, global mutable state, and success-shaped fallbacks.
- Use `unsafe` only for a demonstrated technical need. Every block requires a
  narrow scope, justification, documented safety invariants, and tests.

## Error handling

- Define module-specific errors where they improve clarity.
- Distinguish invalid input, missing records, corrupted data, authorization
  failure, I/O failure, encryption failure, transaction failure, and recovery
  failure.
- Never expose passphrases, keys, or unnecessary sensitive data in errors or
  logs.
- Do not publish staged state after an uncertain or failed write.
- Poison or make unusable an open handle whose write outcome is uncertain.

## Architecture and dependencies

- Do not add another database engine or wrapper as the implementation backend.
- Keep Storage, Engine, Query, Index, Transactions, Recovery, Crypto, Security,
  Service, API, Audit, Backup, Config, and Error responsibilities separated.
- Do not expose raw page images, file offsets, or volatile IDs through public
  API surfaces.
- Review every dependency for purpose, maintenance, license, origin, and
  security impact.
- Review cryptography dependencies before use and do not implement custom
  encryption algorithms.
- Document direct dependencies under `docs/dependencies/`.

## Project-specific safeguards

- Existing v2 format behavior remains unchanged unless an explicit, approved
  decision requires a compatible separate format.
- The Phase-1 Page Manager remains volatile and unchanged unless a separately
  approved persistent format is being implemented.
- Persistent v3 work must not begin until independent architecture and auditor
  approval is recorded.
- Existing tests may not be removed or weakened.

## Verification

For Rust changes, normally run:

```bash
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
```

Add `cargo build --all-targets` and `cargo doc --no-deps` when the affected
scope warrants full build and documentation verification.

## Completion report

Document:

- implemented functions;
- changed files;
- technical decisions;
- dependencies;
- tests and results;
- known limitations;
- open tasks.

The full source specification is in
[re-load • rust enginerring.md](./../re-load%20•%20rust%20enginerring.md).
