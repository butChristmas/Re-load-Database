# Changelog

This project follows practical release notes, with the limitations of an
unreleased beta explicitly stated.

## 0.1.0-beta

### Added

- Encrypted V2 key/value database create/open lifecycle.
- Atomic write batches and prefix scans.
- Restricted `PUT`, `GET`, `DELETE`, and `SCAN PREFIX` query language.
- Loopback-only beta HTTP API with bearer authentication.
- Verified backup, restore, compact copy, rekey copy and integrity verify commands.
- Explicit database close API.
- Configurable loopback bind address.
- Liveness and readiness health endpoints.
- JSON 404/405 handling.
- In-memory account/role/authorization/session foundations.
- In-memory audit hash-chain foundation.
- Status, threat-model and operator-runbook documents.

### Known limitations

- No persistent accounts, roles, sessions or audit subsystem.
- No end-user/API authorization integration.
- No independent security review or production/sensitive-data approval.
- No incremental backup.
- No in-place compaction/rekey.
- No persistent V3 backend.
- No broad production crash or cross-platform durability guarantee.
- No public or proxied HTTP deployment support.
