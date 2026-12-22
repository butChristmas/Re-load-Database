# V3 Platform and Durability Matrix

## Status

**Normative gate for persistent v3 implementation only.**

This document has not yet been independently reviewed. It does not approve
v3 implementation or replace the v3 architecture review.

The project currently runs on Windows and may be built for other platforms,
but v3 is not approved on any platform until the matrix below is verified
against the final Rust implementation and test environment.

## Durable-operation classes

The v3 implementation distinguishes these operations:

1. create a new v3 file;
2. append and synchronize data/catalog records;
3. append and synchronize a commit record;
4. set/truncate a file length during torn-tail recovery;
5. create a staging file for backup, restore, migration, compaction, or rekey;
6. atomically publish a staged file at a final destination;
7. remove a staging or abandoned destination.

No operation may claim a durability guarantee that has not been implemented
and fault-tested for the current platform.

## Minimum implementation matrix

| Platform/family | Status | File sync | Directory sync | Rename/no-overwrite | Locking |
| --- | --- | --- | --- | --- | --- |
| Windows NTFS | Unapproved, requires testing | `File::sync_all` plus implementation-specific volume checks | Sync parent directory handle when supported; document OS/permissions failures | `MoveFileExW` without replace, or equivalent; parent directory sync after successful rename | `fs4`/existing advisory lock, plus test no-follow behavior |
| Windows ReFS | Unapproved, requires testing | `File::sync_all` plus implementation-specific volume checks | Sync parent directory handle when supported | No-replace publication and parent sync | `fs4`/existing advisory lock |
| Linux ext4/xfs/btrfs | Unapproved, requires testing | `fsync` through `File::sync_all` | `fsync` parent directory | `renameat2(..., NOREPLACE)` or equivalent | Advisory lock; test stale-lock/crash behavior |
| macOS APFS/HFS+ | Unapproved, requires testing | `fsync` through `File::sync_all` | `fsync` parent directory | `renameatx_np`/no-replace equivalent | Advisory lock |
| Other OS/filesystem | Unsupported | Reject v3 operation | Reject v3 publication | Reject v3 publication | Reject v3 operation |

The matrix is normative only after the platform-specific primitives, error
handling, and crash tests are implemented. It must not be inferred from Rust
standard-library portability alone.

## Platform primitives

Before a platform can be marked approved:

- write complete record envelopes and ciphertext only through bounded
  `write_all` loops;
- use `sync_all` after data/catalog append and after commit append;
- synchronize the containing directory after:
  - first creation;
  - successful no-replace rename;
  - rejected or removed temporary name cleanup where supported;
- synchronize the destination directory after restoration or migration;
- verify file and directory handles remain to the intended location;
- reject symlinks and non-regular files for database targets;
- reject target paths on unsupported, volatile, or no-flush storage until
  explicitly reviewed.

Windows directory-handle synchronization must use a documented API and
document its success/failure behavior. The project must not claim directory
durability merely because `File::sync_all` succeeded.

## Locking and concurrent access

The v3 initial contract remains single-writer. The implementation must hold
the existing advisory file lock for the complete open/write/commit lifetime.
Lock acquisition must precede header read, recovery, append, compaction,
backup, restore, migration, or rekey publication that reads or changes the
database.

Locking is advisory. It is not a security boundary against hostile processes.
External processes ignoring locks must not be able to redirect publication
paths, replace open files, or bypass integrity validation.

## Platform-specific rejection

If a required primitive is unavailable:

- creation, append, and normal open may be allowed only if their fallback
  behavior has passed the platform matrix;
- backup/restore/migration/rekey/compaction publication must fail closed;
- no rename or no-replace claim may be made;
- the caller must receive a platform or durability error, not success.

Until Windows and the chosen Linux/macOS variants are individually tested,
the project must label every v3 capability `platform-unverified`.

## Platform test requirements

For each approved platform/filesystem combination, tests must cover:

- process crash at every data/catalog/commit `write_all` boundary;
- process crash before and after every `sync_all`;
- process crash after commit sync but before method return;
- process crash after file creation but before parent-directory sync;
- process crash after rename but before parent-directory sync;
- power-loss simulation or the strongest available device/filesystem
  fault-injection method;
- rename collision and existing-destination behavior;
- locked destination and stale file-handle behavior;
- cleanup failure and retry;
- no-clobber behavior under concurrent writers;
- restore and migration to a newly created staging path.

A platform is approved only after the independent Auditor has reviewed these
results and the project owner records the platform/version/filesystem matrix
as approved.
