# V3 Copy, Restore, Migration, Compaction, and Rekey Protocol

## Status

**Normative gate for v3 copy-family operations.**

No copy-family operation may be implemented or exposed until this protocol is
approved independently and the platform durability matrix is approved.

## Shared rules

Every operation in this family uses a create-new staging file and never
writes, truncates, replaces, or rekeys the source in place.

Before publication:

- hold the source lock for the complete copy/verify operation;
- require destination absent with no-overwrite creation;
- write a complete format header and only format-valid records;
- sync the staging file;
- reopen and validate staging independently of the open source object;
- verify logical format identity, commit/root graph, and counters;
- synchronize the destination directory after any successful rename;
- report success only after final validation and publication sync.

No source or destination may be a symlink or non-regular file. No publication
may overwrite an existing destination unless a dedicated replace operation is
approved separately.

## Ordinary failure

On ordinary failure:

1. reject further work in the current operation;
2. close staging handles;
3. remove the staging file only if it is still known and has not been renamed;
4. preserve the source;
5. preserve any existing final destination;
6. report the original failure plus cleanup failure if cleanup fails.

Cleanup failure is visible and does not turn the operation into success.

## Uncertain outcome

After append/sync or rename begins, the operation may have reached an
uncertain state. The operation must:

- poison the active source/destination handle;
- avoid guessing whether publication occurred;
- require reopen or explicit result verification;
- never overwrite or remove an existing destination without an approved
  no-clobber/identity check.

Retry is allowed only after the caller explicitly verifies the destination.
Automatic retry must not overwrite a valid destination.

## Backup

For v2 backup, preserve current byte-copy semantics and format dispatch.

For v3 backup:

1. hold an exclusive source lock;
2. snapshot or validate the latest committed root under that lock;
3. copy the complete v3 file to staging through bounded I/O;
4. sync staging;
5. close/reopen staging and run v3 recovery verification;
6. verify format identity and committed graph;
7. synchronize the destination directory;
8. publish through no-replace semantics;
9. return success only after independent reopen and verification.

Backup must not change the source file. A source file change after snapshot
is not included unless the source implementation provides an explicit snapshot
protocol.

## Restore

Restore is destination publication, not source repair:

1. open and validate the backup source without modifying it;
2. dispatch v2 or v3 validation according to the explicit format header;
3. create an absent staging destination;
4. copy and sync the complete source;
5. reopen staging and run format-specific recovery/verification;
6. verify logical and cryptographic identity;
7. publish staging to the requested destination using no-overwrite rules;
8. synchronize the parent directory;
9. reopen the final destination and verify it before success.

A source torn tail is restored only according to the source format's approved
recovery policy. Restore must not silently truncate a v3 complete invalid
record or v2 complete invalid frame.

## Migration v2 to v3

Migration remains a copy to a new v3 destination:

1. open and fully verify v2;
2. require an absent destination;
3. create v3 staging with a new header, salt, verifier nonce, and fresh key;
4. transform all verified v2 current key/value records to v3 logical bodies;
5. construct overflow pages, data pages, catalog, counters, and the first
   commit with checked allocation;
6. sync staging;
7. close/reopen staging and compare its complete logical key/value model with
   the v2 source;
8. publish staging through no-overwrite rules;
9. sync the parent directory;
10. reopen the final destination and compare again.

Migration must leave v2 unchanged on success or failure. An interrupted
destination is not a database candidate; retry requires explicit collision
handling and full verification.

## Compaction

Compaction produces a new v3 file containing only the latest committed graph:

- stage every live key/value record with fresh or format-approved key policy;
- regenerate pages, overflow chains, catalog nodes, commit chain, and counters;
- set commit sequence to `1` in the new file;
- set next-ID counters based on the compacted logical population only;
- do not expose historical COW records;
- sync, verify, publish no-overwrite, sync directory, and reopen.

Compaction does not mutate the source. The source must remain valid if staging
fails or publication is uncertain.

## Rekey

Rekey creates a new v3 file with a new passphrase-derived key:

- use a fresh header UUID, salt, verifier nonce, key, and record nonces;
- rewrite the complete committed logical graph;
- reset commit sequence and record/catalog/page offsets according to the
  destination format rules;
- sync, verify, publish no-overwrite, sync directory, and reopen.

Rekey must not derive one nonce deterministically from a page ID or reuse
source nonces. Source and old backups remain intact and do not acquire a new
password.

## Publication retry

After crash or uncertain rename:

- persist an operation manifest in a separate staging file before publication:
  operation type, source format/identity, destination format/identity,
  staged-file cryptographic digest and length, expected final logical graph
  identity, staging/final paths, and status; sync and validate it before
  rename.
- A manifest is never sufficient on its own: the final file is always
  reopened and independently format-validated. A missing manifest forces
  fail-closed handling; it must not permit identity guesswork or overwrite.
- scan the staging path and final destination independently;
- classify staging and final files by format header and full validation;
- require an operation manifest that records the operation type, source
  identity, requested destination identity, and expected final identity;
- for migration, compaction, restore, and rekey, the expected final identity
  is the validated format UUID/header identity plus the complete logical
  key/value graph and format-identity-equivalent commit graph;
- for v2/v3 byte backups, the expected final identity is an approved
  cryptographic digest of the exact source bytes and the staged/final byte
  length; a valid unrelated database is never sufficient;
- for restore, additionally require format identity and source logical
  equivalence appropriate to the source format;
- if final is absent and staging is valid, publication may be resumed only
  under no-overwrite publication rules and with the manifest identity
  still matching staging;
- if final exists and is valid, no second destination write is allowed;
  it is complete only if it matches the manifest expected identity;
- if final exists but is invalid or format-incompatible, fail closed and do
  not overwrite or delete it automatically;
- if staging exists but is invalid, remove only after an approved collision/
  cleanup check.

Publication is never inferred merely from a filename existing.
