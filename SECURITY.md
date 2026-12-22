# Security Policy

## Supported beta status

Re-load • Database is a beta. The repository does not claim production or
sensitive-data readiness and no comprehensive independent security review has
approved that use.

The loopback HTTP API:

- is intended only for a same-machine website backend;
- uses one shared bearer credential;
- does not provide end-user identity or granular authorization;
- does not provide TLS, public deployment or proxy support.

Do not use public, production or sensitive datasets unless a separately
completed security design and independent review explicitly approve it.

## Reporting vulnerabilities

Do not publish a newly discovered vulnerability in a public issue before
maintainers have had a reasonable opportunity to respond. Provide:

- affected version and platform;
- minimal reproduction;
- impact and threat model;
- suggested mitigation, if available;
- whether the report contains secrets or sensitive data.

Remove secrets and syntheticize data before sharing logs or attachments.

## Repository security boundaries

- The host OS and privileged processes are trusted only to the extent of the
  documented threat model.
- Advisory file locks are not hostile-process security boundaries.
- The database passphrase cannot recover lost data.
- Environment variables are beta convenience for secrets, not a production
  secret-management boundary.
- Persistent V3 remains inactive until its documented gates are satisfied.
