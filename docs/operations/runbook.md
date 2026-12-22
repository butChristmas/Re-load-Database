# Operator Runbook

This runbook covers the current beta. It does not establish a production or
sensitive-data operating approval.

## Synthetic and disposable data

Use synthetic or disposable data while developing and testing the beta. Losing
the passphrase means losing access to protected database data.

## Create or open a database

Run:

```text
re-load-database <database-file>
```

The executable prompts for a new passphrase and confirmation if the path does
not exist. Existing files require the database passphrase.

## Maintenance

All maintenance passphrases are read interactively:

```text
re-load-database backup <database-file> <destination>
re-load-database verify <database-file>
re-load-database compact <database-file> <destination>
re-load-database rekey <database-file> <destination>
re-load-database restore <backup-file> <destination>
```

Copy and restore destinations must not already exist. Verify integrity before
and after a restore or copy. A backup or copy must not be treated as a successful
restore until the destination has been validated.

## HTTP beta

Set `RELOAD_DB_PASSWORD` and `RELOAD_DB_API_TOKEN` through an appropriate
local secret mechanism, then run:

```text
re-load-database serve <database-file>
```

The service listens only on `127.0.0.1:8731`. Do not expose it publicly or
through a proxy without a separately designed authentication, authorization,
TLS and deployment model.

## Incident and recovery guidance

1. Stop the database/API process and avoid repeatedly opening or modifying the
   file.
2. Preserve the original file and relevant logs; do not overwrite the source
   with an unverified copy.
3. Run `verify` only after obtaining the passphrase and confirming the file
   identity and storage state.
4. Restore to a new destination and validate the restored file.
5. Check backup provenance and passphrase/key separation.
6. Record actions and failures without putting passphrases, API tokens or
   encryption keys into logs.

## Known operator boundaries

- account/role sidecars and TOTP foundations exist, but complete account/API
  administration and MFA recovery-factor lifecycle are not complete;
- audit sidecar/runtime foundations exist, but complete externally authenticated
  service audit integration is not complete;
- no independent backup-key lifecycle;
- no anti-rollback anchor;
- no broad crash or cross-platform copy durability guarantee;
- no persistent V3 backend;
- no claim of production/sensitive-data readiness.
