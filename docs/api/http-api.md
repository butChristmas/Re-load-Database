# Beta HTTP API

## Status and intended use

The project remains in **Beta**. This HTTP API is a same-machine integration
surface for a website's server-side backend. It is not intended to be called
directly by browser JavaScript or exposed to a public network or public proxy.
Browser use and public exposure are unsupported. The API binds to
`127.0.0.1:8731` by default and rejects non-loopback bind addresses. Set
`RELOAD_DB_BIND_ADDRESS` to another loopback `IP:port` SocketAddr when needed,
for example `127.0.0.1:9000` or `[::1]:9000`. There is no CORS configuration.
Loopback binding does not provide website-user
authentication or authorization and does not protect a compromised host.

Use only disposable, synthetic data for Beta testing. Scoped internal security
reviews exist, but no comprehensive independent review has cleared the API or
database for production or sensitive data.

The API uses one bearer token for all database operations. Optional account
sidecar sessions provide a limited role-check foundation, but do not constitute
a complete account, MFA recovery-factor, persistent-session or complete service
audit subsystem. The API also lacks production rate limiting, TLS for remote
deployment and protection against a compromised host. Keep the website's
authentication and authorization in its backend and never send the database
token to a browser. Remote or production deployment requires a separate
security design and independent review.

When `RELOAD_DB_SECURITY_SIDECAR` and `RELOAD_DB_SECURITY_PASSWORD` are set,
the service also exposes `POST /v1/security/login`. It authenticates against
the encrypted account sidecar and returns an opaque Base64 session value.
Call protected routes with `Authorization: Session <session>`. Session
authorization uses the account roles; Bearer authentication remains available
for the beta service credential. Session persistence across service restarts
is not provided; sessions are volatile.

`POST /v1/security/logout` accepts the same `Authorization: Session <session>`
header and revokes that session. Subsequent protected requests with the revoked
session return `401`.

## Starting the service

Create the encrypted database first by running the local console and entering
a strong passphrase. Exit the console before starting the service because the
database file allows one open handle at a time.

Provide these secrets through a secret manager or the service's protected
environment configuration; do not put real values in source code, command
history, deployment files, or logs:

- `RELOAD_DB_PASSWORD`: passphrase for the existing encrypted database.
- `RELOAD_DB_API_TOKEN`: random token containing 32–4096 visible ASCII bytes.

Then run:

```text
cargo run -- serve .\local-test.db
```

The service opens the existing file and exits with an error if it cannot open
it. It does not create a new database. It listens on `127.0.0.1:8731`; Ctrl+C
requests graceful shutdown.

Generate the API token using a cryptographically secure random generator. For
example, PowerShell can create a fresh base64 token for the current process:

```powershell
$bytes = New-Object byte[] 32
$rng = [Security.Cryptography.RandomNumberGenerator]::Create()
$rng.GetBytes($bytes)
$env:RELOAD_DB_API_TOKEN = [Convert]::ToBase64String($bytes)
$rng.Dispose()
```

Set `RELOAD_DB_PASSWORD` using a protected secret source as well. Environment
variables are convenient for local Beta integration only; they are not a
production-grade secret-management system and do not isolate secrets from
process or host access.

## Authentication and payloads

All protected `/v1/` routes require either the beta bearer credential:

```http
Authorization: Bearer <RELOAD_DB_API_TOKEN>
```

or an optional account session:

```http
Authorization: Session <session>
```

The bearer credential bypasses account roles. Session authorization is not a
complete persistent account/revocation model. Missing or invalid credentials return `401`. `/health`, `/health/live`, and
`/health/ready` are unauthenticated and reveal no database content. `/health`
and `/health/live` report process liveness; `/health/ready` reports whether the
database is currently available for an operation.

Unknown routes return JSON `404 {"error":"not_found"}`. Supported routes called
with an unsupported method return JSON `405 {"error":"method_not_allowed"}`.

Keys are UTF-8 strings. Values are arbitrary bytes transported as standard
Base64. `PUT` accepts JSON bodies up to 1 MiB and decoded values up to 512 KiB.
Prefix scans return at most 100 records and 512 KiB of raw key/value data; an
oversized scan is rejected rather than silently truncated. The fully
JSON-serialized scan response is also limited to 1 MiB, including Base64 and
JSON escaping overhead.

### Health

```http
GET /health
GET /health/live
GET /health/ready
```

The legacy `/health` endpoint and both dedicated endpoints currently return
the plain text `ok` while successful. `/health/ready` returns `503` with
`database_busy` if the database mutex is temporarily unavailable.

### Insert or replace a record

```http
PUT /v1/records
Content-Type: application/json

{"key":"users:1","value_base64":"eyJuYW1lIjoiZGVtbyJ9"}
```

Returns `204 No Content` on success.

### Read a record

```http
GET /v1/records/users%3A1
```

Returns `200` with `{"key":"users:1","value_base64":"..."}`, or `404` when
the key does not exist.

### Delete a record

```http
DELETE /v1/records/users%3A1
```

Returns `204 No Content`. Deleting a missing key is also successful.

### Scan by prefix

```http
GET /v1/records?prefix=users%3A&limit=100
```

`limit` defaults to 100 and must be in `1..=100`. Returns a JSON array in
bytewise key order. If the prefix matches more records than the requested
limit, the request returns `413`; it does not return a partial result.

## Beta limitations

The API has a beta service credential and optional account-session foundations.
It has no complete persistent/API account administration, MFA recovery-factor
lifecycle, persistent session lifecycle, complete externally authenticated
service audit subsystem, production rate limiting or TLS. CORS absence does not make browser use safe or supported.
Protected routes allow at most 16 authenticated requests in flight; excess
requests fail fast with `503 service_busy`. This is a concurrency cap, not a
request-rate limiter or a request timeout.

Database file locking is advisory. It coordinates cooperating processes but
cannot stop a hostile process that ignores locks or controls the filesystem
path. Existing database files reject final-component symlinks/reparse points
and non-regular targets, but ancestor components are not validated; path
replacement after open remains possible. Windows cleanup deletes by the
created-file handle; Unix cleanup checks the created file identity relative to
a retained parent directory and then calls `unlinkat`. That Unix check/unlink
sequence is not atomic against a process able to modify the parent directory.
Operators must protect the database path and parent directories from
symlinks, redirection, and unauthorized replacement.

There is no anti-rollback anchor. Replacing the database with an older valid
copy cannot currently be detected. V2 runtime policy caps the journal at 1
GiB, live records at 50,000, live key/value payload at 128 MiB, and estimated
recovery charge at 512 MiB. The charge is not a process-RSS cap, and recovery
loads the complete live set subject to these limits. Older otherwise-valid
files above a limit are refused without automatic modification.

Journal writes call `sync_all`, and incomplete final journal frames can be
recovered, but broader crash recovery is not production-grade. Copy and restore
operations create a separate destination and do not replace or compact the
source in place. These operations also do not separately synchronize the
parent directory, so directory-entry durability across a host crash is not
guaranteed. They must not be described as stronger platform-wide crash or
durability guarantees.

## Example server-side request

A website's backend can call the local API from the same host:

```javascript
const response = await fetch("http://127.0.0.1:8731/v1/records", {
  method: "PUT",
  headers: {
    "Authorization": `Bearer ${process.env.RELOAD_DB_API_TOKEN}`,
    "Content-Type": "application/json"
  },
  body: JSON.stringify({
    key: "users:1",
    value_base64: Buffer.from(JSON.stringify({ name: "demo" })).toString("base64")
  })
});
```

The token must remain server-side. Do not proxy this API publicly without
first adding the missing identity/authorization model, TLS termination,
rate-limiting, audit controls, and independent security review.
