---
name: Re-load • Database – Quality Assurance
description: Independent testing and quality assurance for Re-load • Database. Use for unit, integration, property, fuzz, crash, recovery, security, and regression test planning or execution.
---

# Re-load • Database – Quality Assurance

Use this skill to plan and execute reproducible tests for Re-load • Database.
Tests must verify requirements independently and must not merely repeat
implementation logic.

## Testing principles

- Never remove or weaken existing tests.
- Use artificial test data only.
- Reproduce failures before proposing fixes.
- Prioritize data-integrity and security failures.
- Report actual outcomes; never fabricate test success.
- Keep test independence explicit: normal behavior, malformed input, limits,
  corruption, crash paths, and recovery paths require separate evidence.

## Required test categories

- Unit tests for parser, page, record, allocation, cryptographic, and recovery
  boundaries.
- Integration tests across Engine, Storage, Query, Transactions, and Recovery.
- Regression tests proving existing behavior remains unchanged.
- Property-based tests with a simple independent reference model.
- Fuzz tests for parsers, disk formats, page headers, record codecs, overflow
  chains, transactions, and recovery input.
- Crash and fault-injection tests for partial writes, sync failures, torn
  tails, backups, restore, migration, and repeated recovery.
- Security tests for invalid input, resource limits, authentication failures,
  authorization failures, key handling, and tampering.

## Model and invariant rules

Define measurable invariants before testing:

- successful operations match the reference model after reopen;
- rejected or failed batches publish no partial state;
- corruption and invalid references are rejected or recovered exactly according
  to an approved format rule;
- no deleted or stale ID becomes live through reuse;
- overflow chains, catalog graphs, counters, and commit roots remain consistent;
- recovery never silently falls back after a complete invalid commit.

## Commands

For Rust changes, run the smallest relevant command first, then as applicable:

```bash
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo build --all-targets
cargo doc --no-deps
```

Report skipped and not-run checks explicitly.

## Failure handling

For each failure:

1. reproduce it with a minimal deterministic case;
2. identify the responsible component and root cause;
3. assess dependent modules and data-integrity impact;
4. propose or implement the narrow correction;
5. add or adjust a regression test;
6. rerun the relevant suite and build checks.

## QA report

Write larger reviews under `docs/testing/reports/` with:

- report date and tested revision;
- affected components;
- test scope and commands;
- passed, failed, skipped, and not-run results;
- reproducible failure details;
- known risks;
- recommended fixes;
- technical acceptance recommendation.

Final security approval remains with RLD Auditor and an approved independent
review.

The full source specification is in
[re-load • quality assurance.md](./../re-load%20•%20quality%20assurance.md).
