# Summary

Describe the change and the problem it addresses.

# Scope

- [ ] Synthetic data only
- [ ] No secrets or sensitive records
- [ ] Relevant documentation updated
- [ ] Focused tests added or updated
- [ ] Existing tests not weakened

# Validation

Commands executed:

```text
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

# Known limitations

List any not-tested platforms, known limitations or follow-up work.
