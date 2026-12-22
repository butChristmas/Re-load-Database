# Threat Model and Security Boundaries

This document describes the current beta boundary. It is not a security
approval or claim that sensitive or production data is protected adequately.

## In scope

- local create/open/read/write/delete operations on a single database file;
- the loopback HTTP beta service;
- the restricted query language;
- encrypted V2 journal storage and maintenance copy operations;
- local operator and application processes.

## Assets

- database key/value records;
- database passphrases and API credentials;
- encryption keys held temporarily in process memory;
- backup and restore destinations;
- audit and security state (planned);
- database, backup and operator configuration.

## Trust boundaries

1. **Host boundary:** a compromised operating system, user account or privileged
   process can read process memory, configuration, database files or backups
   allowed by host policy. Encryption does not protect against a compromised
   host.
2. **Database file boundary:** cooperating processes are coordinated partly by
   advisory locking. Advisory locks are not a security boundary against
   processes that ignore them or hostile filesystem writers.
3. **Parent directory boundary:** final-component symlinks/reparse points are
   rejected, but ancestor path components are not fully protected. A writer
   of a parent directory can affect path resolution and cleanup assumptions.
4. **Loopback boundary:** loopback binding limits network reach but does not
   provide end-user identity, authorization, TLS or resistance to a compromised
   host.
5. **Application boundary:** the HTTP beta API has one shared bearer credential.
   It does not represent individual users or granular roles.
6. **Recovery boundary:** torn-tail recovery of an incomplete final frame does
   not establish broad crash or cross-platform durability guarantees.
7. **Backup boundary:** copy operations create separate destinations and do not
   replace or in-place compact the source. Cross-platform copy durability and
   independent backup-key separation are not complete.

## Current security controls

- Argon2id-derived keys and XChaCha20-Poly1305 authenticated encryption;
- authenticated header/frame or page formats;
- bounded parsers and resource policies;
- loopback-only beta HTTP binding;
- bearer authentication for database routes;
- exclusive advisory file locking;
- final-component regular-file and symlink/reparse-point checks.

## Known gaps

- account/role sidecars and coarse authorization foundations exist;
- sessions are volatile and revocation/persistence lifecycle is incomplete;
- audit sidecars/runtime login/logout foundations exist, but complete externally
  authenticated service audit integration is not complete;
- TOTP MFA foundations exist; recovery-factor lifecycle is incomplete;
- no credential/identity rate limiting;
- no TLS;
- no anti-rollback anchor;
- no independent backup-key lifecycle;
- no production-grade crash and directory durability claim;
- no independent security release.

## Explicit non-goals

The following must not be inferred from loopback binding or encryption:

- that the host is trusted;
- that API-token possession identifies a user;
- that every API operation is authorized;
- that a backup passphrase loss is recoverable;
- that older valid database copies cannot replace newer state;
- that public or proxied network deployment is supported.
