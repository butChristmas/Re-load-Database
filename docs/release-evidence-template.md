# Release Evidence Template

Copy this template for each candidate release and fill it only with evidence
that was actually obtained. Do not mark an item complete from a workflow
definition alone.

- Release tag:
- Commit:
- Candidate URL:
- License/ownership decision:

## CI

- Windows CI run URL and result:
- Ubuntu CI run URL and result:
- Rust toolchain:
- macOS status:

## Synthetic-data smoke

- OS/architecture/filesystem:
- `--help` and `--version`:
- create/open/write/reopen:
- verify:
- backup/restore:
- compact/rekey:
- API loopback/CRUD/scan:
- tamper/wrong-passphrase/no-overwrite:

## Artifacts

| Artifact | Downloaded? | Size | SHA-256 |
|---|---|---:|---|

- `SHA256SUMS` asset downloaded and independently verified: [ ] no [ ] yes
- Unexpected extra/missing assets: 

## Review status

- Internal review:
- Independent security review: not performed / performed, reference:
- Production/sensitive-data approval: not performed / performed, reference:
- Persistent V3 approval: not applicable / not obtained / obtained, reference:

## Known limitations

Attach or link the final README/status/checklist snapshot used for the release.
List unresolved P0 items and unsupported platforms/features explicitly.
