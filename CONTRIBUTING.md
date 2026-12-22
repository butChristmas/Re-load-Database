# Contributing

## Scope

Use only disposable, synthetic data. Do not add secrets, production
passphrases, API tokens or sensitive records to issues, commits or tests.

## Development

```text
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo doc --no-deps --all-features
```

Run the smallest relevant test target first, then the workspace checks.

## Change requirements

- Read the relevant architecture and format documents before storage changes.
- Do not claim production or sensitive-data readiness.
- Keep persistent V3 inactive until its documented approval gates are met.
- Add focused tests for behavior introduced or corrected.
- Do not weaken or remove existing tests to obtain a passing run.
- Report failures and unexecuted platform tests honestly.

## Security-sensitive changes

Cryptography, key management, authorization, sessions, audit and recovery
changes require review across Architecture, Crypto/Security, Testing and
Audit roles. External security review cannot be represented by this
repository's internal review.
