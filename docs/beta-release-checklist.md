# Open Beta Release Checklist

This checklist is a release-readiness aid, not a security approval.

## Required before publishing binaries

- [x] `cargo fmt --all -- --check`
- [x] `cargo test --workspace`
- [x] `cargo clippy --workspace --all-targets -- -D warnings`
- [x] `cargo doc --no-deps --all-features`
- [x] `cargo build --release`
- [ ] Windows and Unix smoke tests with synthetic data
- [ ] macOS hosted Runner matrix verified; macOS artifacts are not published until
  runner availability and platform architecture are verified
- [x] CLI `--help` and `--version`
- [ ] create/open/write/reopen/verify/backup/restore smoke test
- [x] loopback API smoke test
- [ ] artifact checksums recorded
- [x] no secrets or synthetic credentials included
- [x] release notes and known limitations included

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
