# Project Status and Release Gates

This document is the human-readable source of truth for implementation,
test, review, and release status. It must be updated whenever the status of a
component changes.

## Status values

- **planned**: specified or designed, but not implemented;
- **implemented**: working code exists;
- **tested**: targeted tests exist and pass in the reported environment;
- **internally reviewed**: a repository-internal role or review completed;
- **independently reviewed**: a separate external reviewer completed the review;
- **released**: formally approved for the stated scope.

"Implemented" does not imply "tested", and "tested" does not imply "approved".

## Current component status

| Area | Status | Scope and known boundary |
|---|---|---|
| V2 encrypted key/value storage | implemented / tested / internally reviewed | Beta; no production or sensitive-data claim |
| V2 crash-tail recovery | implemented / tested / internally reviewed | Incomplete final-frame recovery only; broader crash and platform durability remain limited |
| Query language | implemented / tested / internally reviewed | Restricted `PUT`, `GET`, `DELETE`, `SCAN PREFIX` language; mutation-only atomic batches |
| HTTP API | implemented / tested / internally reviewed | Loopback-only beta; one bearer credential |
| Backup, restore, compact copy, rekey copy | implemented / tested / internally reviewed | Separate destination copies; no incremental backup implementation |
| Volatile page manager and page codecs | implemented / tested / internally reviewed | Not the persistent engine backend |
| Persistent V3 | planned | Codec foundation exists only; persistent I/O, recovery and engine integration are not approved |
| Accounts and roles | implemented foundation / encrypted sidecar / CLI / API login / TOTP MFA / tested | Role/action authorization, account credentials and TOTP MFA foundations exist; sidecar persistence and wrong-passphrase tests exist; optional API login/session authorization are integrated |
| Sessions | implemented foundation / API / tested / volatile | Opaque session IDs, expiry, logout/revoke and API authorization exist; no persistence across service restarts |
| Audit | implemented foundation / encrypted sidecar / runtime login/logout events / tested | Hash-chain verification and encrypted sidecar persistence exist; optional service security runtime emits in-memory login/logout events, with no complete persistent externally authenticated audit subsystem |
| Administration | CLI foundation / not complete | CLI initializes sidecars, creates/lists accounts, enrolls MFA, changes roles and deactivates accounts; complete API/policy/key administration is not implemented |
| Incremental backup | planned / not implemented | |
| In-place compaction/rekey | planned / not implemented | Current copies create separate destinations |
| Independent security release | not achieved | No external independent review is claimed |

## External gates are not implementation substitutes

The following cannot be closed by repository tests or internal Agent review:

- independent V3 design and implementation/security approval;
- incremental backup/restore format review and implementation approval;
- in-place replacement/compaction/rekey protocol approval;
- platform/filesystem durability certification;
- independent security review and production/sensitive-data approval.

## Persistent V3 gate

Persistent V3 must remain inactive until all of the following have been
completed and documented:

1. an independent follow-up review resolves the current V3 NO-GO;
2. architecture, resource limits, page format, recovery and copy protocols are approved;
3. platform and filesystem durability requirements are verified;
4. persistent I/O, recovery, engine/CLI integration and copy operations pass targeted tests;
5. a new independent implementation/security review finds no blocking issue.

Until then, V3 codec modules are not to be described as persistent storage,
the public engine or CLI backend.

## Production/sensitive-data release gate

No claim of production or sensitive-data readiness is made. A release for those
scopes requires, at minimum:

- accounts, roles, authorization and sessions;
- an implemented and tested audit subsystem;
- approved key lifecycle and secret management;
- approved crash, recovery and platform durability;
- full and incremental backup/restore with regular restore drills;
- end-to-end permission, fuzz, tamper and crash testing;
- resolution of all critical findings;
- independent security review and formal release documentation.
