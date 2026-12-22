# Architecture Overview

## Status

This document records the current boundaries and implementation status. The
project remains in **Beta**. An encrypted local key-value journal and restricted
`PUT`/`GET`/`DELETE`/`SCAN PREFIX` query parser are implemented. Atomic write
batches, a read-only integrity check, and recovery of an incomplete final
journal frame are supported.
End-user authentication foundations, role-based authorization foundations,
sidecar audit foundations and volatile API sessions exist. Complete account
administration, MFA recovery lifecycle, persistent sessions and externally
authenticated service audit integration remain incomplete. A beta HTTP service is
implemented for same-machine use only; it binds to loopback and authenticates
with one bearer token. Verified encrypted
byte-for-byte backups, validation of restored files, integrity checks, and
compacted copies are supported. A standalone volatile page manager is also
implemented, but is not connected to the engine or persisted in v2. Copy
operations write a new file and do not replace the source; a rekeyed copy can
be created with a new passphrase. The executable provides a local console and
help/version output.
Scoped internal security reviews have identified unresolved risks. No
comprehensive independent review has cleared the Beta for production or
sensitive data.

## Product boundary

The project will provide its own database engine and storage implementation.
An existing database engine must not be used directly or as a hidden storage
backend. The first target is a local process. The beta HTTP listener is strictly
loopback-only; remote access and public network listeners remain out of
scope until end-user authentication, authorization, TLS, rate limiting, and
independent review have been completed.
Loopback binding does not provide end-user identity or authorization and does
not protect against a compromised host. Direct browser use and public or
proxy-based exposure of the API are unsupported.

## Intended component boundaries

These are architectural responsibilities, not a requirement to create empty
modules before they contain working code:

- `storage`: versioned on-disk format, bounded reads/writes, integrity checks,
  and a volatile slotted-page component that is not yet a durable backend.
- `engine`: database lifecycle and coordination of storage operations.
- `transaction` and `recovery`: atomic updates, recovery of incomplete final
  frames, and transaction sequence validation. Backup and restore operations
  are implemented as a separate layer; broader crash recovery remains future
  work.
- `query`: parser and validated query representation; no operating-system
  command or arbitrary file access.
- `security` and `crypto`: authentication, authorization, key handling, and
  reviewed cryptographic-library integration.
- `service` and `api`: validated access to engine operations, defaulting to
  local-only communication.
- `audit`: security-relevant, secret-free, tamper-evident event records.

The page-manager phase-1 design and limitations are recorded in
`docs/decisions/page-manager.md`. It accepts nonempty opaque record payloads up
to 4,020 bytes; overflow records and persistent page integration require a
future versioned storage-format design.

Components should depend on explicit interfaces rather than reaching into
another component's storage internals. Shared interfaces and on-disk format
changes require review before implementation.

## Security and integrity constraints

- Do not invent cryptographic algorithms or store keys/passwords in source.
- Database transaction bodies are encrypted with XChaCha20-Poly1305 using a
  key derived from the passphrase by Argon2id. This is not a production
  security claim; independent review and complete key-management controls are
  still required.
- Treat incomplete writes, process termination, corrupted files, malformed
  queries, and unauthorized operations as expected failure cases.
- The advisory file lock coordinates cooperating processes only; it cannot
  stop a hostile process or a process that ignores the lock.
- Existing database targets are hardened at the final component: Unix opens use
  `O_NOFOLLOW` and regular-file metadata, while Windows opens use
  `OPEN_REPARSE_POINT` and handle metadata to reject reparse points and
  non-regular targets. This does not resist symlinks or reparse points in
  ancestor path components. A process able to modify the parent directory can
  still race path replacement after a handle is opened. Cleanup is bound to
  the created file identity: Windows uses handle deletion, while Unix checks
  the name relative to a retained parent handle before `unlinkat`. The Unix
  identity-check/unlink sequence is not atomic, so parent directories must
  remain trusted. Parent-directory entries are not separately synchronized,
  so directory-entry durability across a host crash is not guaranteed.
- There is no anti-rollback anchor. Replacing the database with an older
  valid copy cannot currently be detected.
- Use synthetic data for development and tests.
- Production use with sensitive data requires the components and independent
  security review described in `.github/copilot-instructions.md`.
- Environment variables are only Beta integration convenience; they are not a
  production secret-management boundary.
- V2 has runtime limits of a 1 GiB journal, 50,000 live records, 128 MiB of
  live key/value bytes, and a 512 MiB estimated recovery charge. The charge is
  not a process-RSS cap; recovery still loads the complete live set.
- Crash-tail recovery of an incomplete final frame and file `sync_all` calls
  are implemented. They do not establish broader crash recovery or a
  cross-platform durability guarantee for copy operations. Copy operations
  write a separate destination and do not replace or compact the source in
  place.

## Next design gate

The current append-only format is specified in
`docs/storage-format/v2.md` and remains in beta. Runtime policy may refuse
otherwise-valid v2 files that exceed its limits; these files are not modified
automatically. Recovery loads the complete key-value set subject to the
documented limits, and compaction creates a separate copy rather than
replacing the source. Remote service access remains a separate design gate.
