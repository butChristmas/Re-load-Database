# Re-load • Database (Beta)

[![CI](https://img.shields.io/badge/CI-configured-blue)](.github/workflows/ci.yml)

> Open-beta software: local, synthetic-data evaluation only. Not approved for
> public, production or sensitive-data use.

**Project status: Open Beta in preparation.** Re-load • Database is an independent
Rust database project for local, synthetic/disposable-data evaluation. It provides
an encrypted local key-value store with an append-only journal, authenticated
transactions, crash-tail recovery, verified backups and restore, compacted-copy
output, and an advisory file lock.

Encrypted account/role sidecars, volatile API sessions and audit-sidecar
foundations are implemented. CLI account role/active-state administration and
TOTP enrollment/verification foundations exist. Complete persistent/API account
administration, recovery factors, persistent session lifecycle, complete service
audit integration and independent security review are not complete. The beta HTTP API is loopback-only
and uses one bearer token; optional encrypted account-sidecar sessions are
available for role checks. It is intended only for a same-machine website backend,
not direct browser
access or public/proxied exposure. Loopback binding does not provide user
authentication or protect a compromised host.
Scoped internal security reviews have identified unresolved risks; no
comprehensive independent review has cleared this Beta for production or
sensitive data.

## License

Licensed under the [MIT License](LICENSE), subject to confirmation of the
assumed copyright holder "Re-load • Technology".

## Current foundation

- A Rust library and command-line executable.
- A versioned, password-encrypted binary file format and atomic write batches.
- An integrity check that compares authenticated on-disk transactions with the
  current in-memory state without repairing the file.
- A standalone, volatile 4-KiB slotted Page Manager with checked page images
  and atomic in-memory batches. It is not connected to the database engine or
  persisted in the v2 journal; records larger than one page are rejected.
- Verified encrypted byte-for-byte backups and validated restore to a new path.
- Compacted encrypted copies containing only current records; the source file
  is left untouched.
- Rekeyed encrypted copies using a new passphrase, without altering the source.
- Ordered prefix scans over the in-memory key index.
- A restricted `PUT`/`GET`/`DELETE`/`SCAN PREFIX` query parser for string
  literals, with a 1-MiB query limit, a 64-token limit, and bounded scans
  (1,000 rows and 16,842,752 raw key/value bytes maximum).
- Argon2id key derivation and XChaCha20-Poly1305 authenticated encryption.
- The executable supports `--help` and `--version`.
- A beta HTTP API offers authenticated record CRUD and bounded prefix scans.
- Architecture and format details are in
  [docs/architecture/overview.md](docs/architecture/overview.md) and
  [docs/storage-format/v2.md](docs/storage-format/v2.md).
- Current implementation/test/review status is tracked in
  [docs/status.md](docs/status.md). Security boundaries and operator procedures
  are in [docs/security/threat-model-and-boundaries.md](docs/security/threat-model-and-boundaries.md)
  and [docs/operations/runbook.md](docs/operations/runbook.md).
- API setup, routes, limits, and security boundaries are described in
  [docs/api/http-api.md](docs/api/http-api.md).

## Development

Install a Rust toolchain with Cargo, then run:

```text
cargo test
cargo build --release
cargo run -- --help
cargo run -- .\local-test.db
```

The local console prompts securely for a new passphrase twice, or for the
existing database passphrase. Enter one query per line:

```text
PUT "user:1" "synthetic example"
GET "user:1"
SCAN PREFIX "user:"
DELETE "user:1"
```

The library also supports mutation-only atomic query batches:

```text
PUT "batch:1" "one"; PUT "batch:2" "two"; DELETE "obsolete"
```

Use `query::execute_batch` for such semicolon-separated batches. Read
statements and mixed read/mutation batches are intentionally rejected; they
require a read/snapshot transaction model that is not implemented yet.

Maintenance operations are also available from the executable. Passphrases
are read through secure prompts and are never command-line arguments:

```text
re-load-database backup <database-file> <destination>
re-load-database verify <database-file>
re-load-database compact <database-file> <destination>
re-load-database rekey <database-file> <destination>
re-load-database restore <backup-file> <destination>
```

The destination must not already exist for copy and restore operations.
`backup` creates a byte-for-byte verified encrypted backup, `compact` creates
a copy containing only current records, `rekey` creates a compacted copy under
a newly chosen passphrase, and `restore` validates and restores a backup to a
new path.

Use only disposable, synthetic data for this trial. The passphrase cannot be
recovered. The console warns that no comprehensive independent security approval
has cleared the Beta for production use.

To start the local HTTP API, first create the database through the console,
then set `RELOAD_DB_PASSWORD` and `RELOAD_DB_API_TOKEN` through a secrets
manager or the current development environment and run. Environment variables
are a convenience for this Beta, not a production-grade secret-management
boundary:

```text
cargo run -- serve .\local-test.db
```

The API opens an existing encrypted database, listens only on
`127.0.0.1:8731`, and requires a randomly generated bearer token containing
32–4096 visible ASCII bytes. Prefix scans are limited to 100 rows, 512 KiB of
raw key/value data, and 1 MiB of serialized JSON. See
[docs/api/http-api.md](docs/api/http-api.md) before connecting an application.

The current dependencies provide Argon2id, XChaCha20-Poly1305, OS randomness,
secret-memory clearing, hidden console password input, and portable advisory
file locking. The Rust library also exposes verified backup, restore to a new
path, integrity verification, compacted-copy output, and rekeyed-copy output.
Maintenance operations are exposed as console commands and library API
functions; they are not exposed as HTTP API routes.

There is no complete persistent/API account administration, MFA recovery-factor
lifecycle, persistent session lifecycle or complete service audit integration,
no production rate-limiting model, no anti-rollback anchor against replacing
the file with an older valid copy, and no production security approval. The API
token authenticates one service
credential; it does not provide end-user identity or authorization. File
encryption alone does not make the beta suitable for sensitive or production
data. Loopback binding does not replace website authentication or authorization,
TLS, host hardening, or a comprehensive independent review. Direct browser use,
public exposure, and public proxying are unsupported.

Existing database files reject final-component symlinks/reparse points and
non-regular targets, but ancestor path components are not validated and a
writer of the parent directory can still race path replacement. Cleanup is
bound to the created file identity: Windows deletes through the retained
handle, while Unix verifies the name relative to a retained parent handle
before `unlinkat`. The Unix identity-check/unlink sequence is not atomic,
so parent directories must be trusted. Parent-directory entries are not
separately synchronized; directory durability is not guaranteed across host
crashes.

The v2 runtime policy caps the journal at 1 GiB, live records at 50,000, live
key/value payload at 128 MiB, and the estimated recovery charge at 512 MiB.
The charge is an enforcement estimate, not a process-RSS cap. Oversized or
over-limit existing v2 files are refused without automatic truncation or
migration. Recovery still loads the complete live key-value set subject to
these limits. Journal writes call `sync_all`, and torn-tail recovery is
supported for an incomplete final frame, but broader crash recovery and
cross-platform copy durability are not guaranteed. Copy operations create a
separate destination and do not replace or compact the source in place.
