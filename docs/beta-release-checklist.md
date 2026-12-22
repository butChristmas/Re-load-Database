# Open Beta Release Checklist

This checklist is a release-readiness aid, not a security approval.

## Required before publishing binaries

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test --workspace`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo doc --no-deps --all-features`
- [ ] `cargo build --release`
- [ ] Windows and Unix smoke tests with synthetic data
- [ ] CLI `--help` and `--version`
- [ ] create/open/write/reopen/verify/backup/restore smoke test
- [ ] loopback API smoke test
- [ ] artifact checksums recorded
- [ ] no secrets or synthetic credentials included
- [ ] release notes and known limitations included

## Required documentation

- [ ] beta status and unsupported-use boundaries
- [ ] threat model and security boundaries
- [ ] operator runbook
- [ ] API setup and limits
- [ ] storage format status
- [ ] V3 non-persistence disclosure
- [ ] test/platform evidence

## External gates

The following remain separate and cannot be checked by compilation or this
repository's internal tests:

- independent security review;
- production/sensitive-data approval;
- supported-platform durability validation;
- persistent V3 approval, if V3 is shipped;
- license/repository ownership decision.

## Release statement

Recommended description:

> Open beta for local, synthetic-data development and evaluation. The loopback
> API and encrypted V2 key/value implementation are not approved for public,
> production or sensitive-data use.
