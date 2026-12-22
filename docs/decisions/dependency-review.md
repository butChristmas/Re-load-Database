# Dependency Review

Review date: 2026-12-21. Resolved versions are recorded in `Cargo.lock`.
Crate metadata, declared licenses, Rust version requirements, and documented
APIs were inspected before use. This is not an independent code audit or
vulnerability scan.

| Dependency | Version | Purpose | Security boundary |
| --- | --- | --- | --- |
| `argon2` | 0.6.0 | Argon2id password-based key derivation | The application fixes KDF parameters by storage format version; this crate does not manage passphrase recovery. |
| `blake2` | 0.11.0 | BLAKE2s-256 checksum for volatile page images | Unkeyed corruption detection only; not authentication or a substitute for outer-frame AEAD. |
| `chacha20poly1305` | 0.11.0 | XChaCha20-Poly1305 authenticated encryption | AEAD protects complete frames; it does not prevent database rollback or whole-file truncation. |
| `ctutils` | 0.4.2 (transitive, lockfile-pinned) | Constant-time helpers used by the existing RustCrypto dependency graph | This version is locked because later compatible releases require Rust 1.87, above the project's Rust 1.85 MSRV. Reassess when intentionally raising the project MSRV. |
| `getrandom` | 0.4.4 | OS-provided randomness for salts and nonces | Entropy errors are surfaced; nonce uniqueness depends on the system CSPRNG. |
| `zeroize` | 1.9.2 | Clearing derived key and CLI passphrase buffers | Does not guarantee all copies inside the process or OS have been erased. |
| `rpassword` | 7.5.5 | Hidden terminal passphrase input | Protects input echo only; it is not authentication or a secure session manager. |
| `fs4` | 1.1.1 | Cross-platform exclusive advisory file locking | Locks are advisory and cannot stop a hostile process that ignores them. |
| `libc` | 0.2.x (Unix only) | `O_NOFOLLOW`/`O_NONBLOCK` for final-component database-target opens and Unix regular-file validation | This hardening rejects Unix symlinks and non-regular targets only; it does not establish ancestor-symlink resistance or directory durability. |
| `windows-sys` | 0.61.2 (Windows only) | `OPEN_REPARSE_POINT` metadata validation and Windows handle classification | It rejects a reparse-point/non-regular final component, but it does not establish ancestor-component resistance or parent-directory durability. |
| `axum` | 0.8.x | HTTP routing and request extraction for the loopback beta API | The service binds to loopback only; this does not provide TLS, end-user identity, or role-based access control. |
| `tokio` | 1.x | Async TCP listener, HTTP service runtime, and graceful Ctrl+C shutdown | Runtime and transport do not make remote exposure safe; current selected version requires Rust 1.85. |
| `serde` / `serde_json` | 1.x | Typed JSON request and response encoding | API payload sizes are bounded; these crates do not validate business authorization. |
| `base64` | 0.22.x | Text transport of arbitrary binary record values | Encoding is not encryption or access control. |
| `subtle` | 2.6.x | Constant-time equality comparison for bearer-token bytes | BSD-3-Clause license; token length is checked separately; this is one shared service credential, not user authentication. |
| `tower` | 0.5.x (dev only) | In-process HTTP API tests through `ServiceExt` | Test-only dependency. |

All listed dependencies except `subtle` declare MIT and/or Apache-2.0
licensing; `subtle` declares BSD-3-Clause. The selected cryptography libraries
are used for their established primitives; no cryptographic algorithm is
implemented by this project. Reassess the complete dependency graph before
release and update this review when versions or usage change.
