# Proposed v3 Persistent Page Format

## Status and scope

**Project status: Beta.**

**Status: revised design proposal; not approved for implementation.**

This document defines a proposed, separately versioned persistent page
backend. It is not implemented and is not an approval for production use.
The first independent RLD Auditor review returned **NO-GO**. This revision
responds to its wire-format and recovery findings, but has not itself received
a second independent review. Persistent implementation must not begin until a new
independent review is recorded and the architecture decision is approved.
This gate does not prohibit retaining or testing the already-existing
crate-internal codec-only code; it forbids turning that foundation into
persistent I/O or public engine integration before approval.

The existing v2 format remains unchanged: it continues to be an encrypted,
append-only transaction journal and remains the only implemented persistent
format. The Phase-1 `PageManager` and page-image implementation remain
unchanged, volatile, crate-internal, and unconnected to the engine. A v3
reader must not reinterpret v2 frames or silently migrate a v2 file.

## Implementation status

The initial crate-internal v3 codec foundation contains header,
record-envelope, AEAD/AAD, data-page, overflow-page, catalog-leaf, commit
payload, and inline key/value codec code. Its focused tests also enforce
nonempty catalog leaves, consistent commit root/live-count pairs, and checked
page-field reads. These are codec-level validations only; they do not establish
that the format is persistently usable. The former crate-internal `V3Store`
I/O/recovery prototype was removed after its graph, tail, page-ID, poisoning,
and resource handling failed the implementation gate. V3 is not exposed by
`Database`, not connected to the public engine or CLI, and not approved for
production use.

RLD Auditor reviewed the prototype and returned **NO-GO** for implementation
and integration. The audit found missing committed-graph validation,
orphan-tail truncation, monotonic page-ID reuse, append/sync poisoning,
full resource bounds, and platform-durability/lock handling. The prototype
was therefore removed, and no further v3 I/O, engine,
migration, backup, restore, compaction, or rekey implementation is permitted
until a later independent review explicitly reverses this NO-GO and approves
the corrected implementation.

Persistent v3 overflow-record support, multi-page/catalog storage,
copy/restore/migration/rekey operations, platform durability approval, and an
independent implementation audit remain unavailable. Existing v2 operations
and Phase-1 volatile page behavior remain unchanged and are covered by the
existing test suite.

The design keeps three responsibilities separate:

1. **Container and file manager:** versioned file header, append-only record
   envelopes, file locking, bounded I/O, and file durability.
2. **Persistent page store:** encrypted page images, page allocation,
   copy-on-write catalog updates, and page recovery.
3. **Record codec and engine:** key/value validation and serialization,
   transaction semantics, the in-memory key index, and publication of
   committed state.

Persistent page images do not contain OS paths, query syntax, or engine
policy. The page store does not decide key/value semantics or expose physical
file offsets through the public `Database` API.

## Architecture decision proposed

Use a new **v3 single-file, append-only, copy-on-write (COW) container**.
Never overwrite a committed page or catalog node in place. A transaction
appends replacement page records and copy-on-write catalog nodes, synchronizes
them, then appends and synchronizes one authenticated commit record. The
commit record is the visibility and durability boundary. A page record by
itself is never a commit.

This proposal chooses COW rather than WAL for the first persistent-page
format. It avoids in-place page torn-write repair and prevents a partially
written set of pages from becoming visible without a committed root. It does
not eliminate the need for authenticated commit metadata, torn-tail handling,
file/directory durability review, or fault-injection tests. The file is
append-only between explicit copy/compaction operations; storage growth and
full-file recovery scans are known costs.

The first implementation is single-writer under the existing exclusive
advisory file lock. It does not promise concurrent readers, snapshots,
multi-process transactions, or rollback detection against replacement by an
older valid file.

## On-disk organization

The file consists of a fixed header followed by fixed-size encrypted record
envelopes:

```text
v3 file = 96-byte header || record[0] || record[1] || ...
record  = 56-byte envelope || 4,112-byte ciphertext-and-tag
```

Each record encrypts exactly one 4,096-byte plaintext image with
XChaCha20-Poly1305, producing 4,112 bytes including the 16-byte tag. Each
physical record is therefore 4,168 bytes. Lengths are fixed in this proposal
to bound parsing and allocation; the ciphertext-length field is still
validated and authenticated. Records are aligned relative to the beginning
of the file after the 96-byte header.

All integers are unsigned little-endian. Unknown versions, record types,
flags, nonzero reserved bytes, invalid lengths, or unsupported algorithms are
rejected. There is no fallback to v1, v2, or plaintext parsing.

### Container header

The v3 header is exactly 96 bytes:

| Offset | Size | Meaning |
| --- | ---: | --- |
| 0 | 8 | Magic `RLOADDB\0` |
| 8 | 2 | Container version (`3`) |
| 10 | 2 | Header length (`96`) |
| 12 | 2 | Cipher suite ID (`1`: XChaCha20-Poly1305) |
| 14 | 2 | KDF profile ID (`1`: parameters below) |
| 16 | 4 | Plaintext page size (`4096`) |
| 20 | 4 | Reserved; must be zero |
| 24 | 16 | Random database UUID |
| 40 | 16 | Random Argon2id salt |
| 56 | 24 | Random verifier nonce |
| 80 | 16 | AEAD verifier tag for empty plaintext |

The verifier tag authenticates bytes `[0, 80)` as associated data. A wrong
passphrase, altered header, unsupported suite/profile, or invalid fixed
parameters causes open to fail. The UUID is generated by the OS CSPRNG and is
authenticated; it is not a secret.

KDF profile 1 is Argon2id v=19, 19 MiB memory, two iterations, one lane, and a
32-byte output, matching the current fixed v2 profile. Parameters are fixed
by the profile and never accepted from an untrusted file. The derived key is
held in zeroizing memory and is not stored in the file. The verifier nonce and
all record nonces are fresh 24-byte values from the OS CSPRNG.

### Record envelope

Every record has a 56-byte cleartext envelope:

| Offset | Size | Meaning |
| --- | ---: | --- |
| 0 | 4 | Ciphertext length (`4112`, including tag) |
| 4 | 1 | Record type: `1` data page, `2` overflow page, `3` catalog page, `4` commit |
| 5 | 1 | Flags; must be zero |
| 6 | 2 | Reserved; must be zero |
| 8 | 8 | Physical record sequence, starting at `1` |
| 16 | 8 | Object ID; type-specific |
| 24 | 8 | Object version; type-specific |
| 32 | 24 | Fresh XChaCha20-Poly1305 nonce |

The full v3 header, all 56 envelope bytes, and the record's absolute file
offset encoded as `u64` little-endian are AEAD associated data. Thus changes
to type, record sequence, object ID/version, nonce, length, header, or physical
location invalidate authentication. A relocated record must be decrypted and
rewritten with a fresh nonce and AAD.

Type-specific envelope identities are canonical: data and overflow records
use `object_id = logical_page_id` and `object_version = page_version`;
catalog records use `object_id = catalog_object_id` and
`object_version = 1`; commit records use `object_id = commit_sequence` and
`object_version = 1`. These values must match the corresponding decrypted
page header. The physical record sequence is independent of commit sequence.
Record sequence starts at `1` and is exactly the one-based record ordinal:
`1 + (file_offset - 96) / 4168`.
All offset multiplication/addition and file growth are checked in `u64`;
an append that cannot represent its full ending offset is rejected before
writing.

Envelope fields are visible. In particular, type, IDs, versions, nonces,
record count, and physical growth/access patterns are not confidential.
Ciphertext length is fixed, but total file size still reveals the number of
appended records.

### Plaintext page header

Every page image is exactly 4,096 bytes and begins with a 64-byte header.
Container version and page-image version are independent:

| Offset | Size | Meaning |
| --- | ---: | --- |
| 0 | 4 | Page magic `RPG3` |
| 4 | 2 | Page-image version (`1`) |
| 6 | 1 | Page type matching the envelope type |
| 7 | 1 | Flags; must be zero |
| 8 | 8 | Nonzero logical page/object ID |
| 16 | 8 | Nonzero object version |
| 24 | 8 | Commit sequence that first publishes this image |
| 32 | 32 | Type-specific header, defined below |

The decrypted header's type, ID, and object version must match the
authenticated envelope. Page parsing occurs only after successful AEAD
authentication. Invalid bounds, type-specific layout, reserved fields, or
references are a hard `InvalidData` error.

The 32-byte type-specific header is defined exactly:

- **Data page:** offset 32 `u16 slot_count`; 34 `u16 free_start`; 36 `u16
  free_end`; 38 `u16 zero`; bytes 40–63 zero.
- **Overflow page:** offset 32 `u64 owner_record_id`; 40 `u32 chunk_index`;
  44 `u32 chunk_count`; 48 `u64 next_page_id`; 56 `u16 chunk_length`;
  bytes 58–63 zero.
- **Catalog page:** offset 32 `u16 entry_count`; 34 `u16 lower_bound`;
  36 `u16 upper_bound`; 38 `u16 level`; 40 `u64 first_child_offset`;
  48 `u64 first_child_object_id`; 56 `u64 first_child_version`.
  The first-child tuple is zero in leaves and required in internal nodes.
- **Commit page:** bytes 32–63 are zero.

For data pages, `slot_count` must be at most 310, `free_start` must equal
`64 + 12 * slot_count`, `free_end` must be in `[free_start, 4096]`, and the
packed payload constraints below apply. An empty data page is not stored in
the catalog. For overflow pages, `chunk_count` is nonzero, `chunk_index` is
less than it, `chunk_length` is 1–4,032, and zero padding follows the chunk.
For catalog pages, `lower_bound` is the byte offset immediately after the
entry array and must equal `64 + 32 * entry_count`; `upper_bound` is exactly
`4096`. The exact tree and child constraints are specified in the catalog
section.

Overflow pages require `chunk_index + 1 == chunk_count` iff
`next_page_id == 0`; otherwise `next_page_id` is nonzero. The final chunk
must also be the only chunk whose next-page ID is zero. Commit-page bytes
32–63 are all zero, with no slot/free-space fields.
Every persisted page's common-header commit sequence is nonzero. For a page
or catalog node first written by a transaction, it equals that transaction's
commit sequence; an unchanged historical page may carry an earlier sequence.

There is deliberately no unkeyed checksum in the v3 page image. XChaCha20-
Poly1305 authenticates the complete page image and identifying envelope.
Structural validation detects invalid decoded state. The Phase-1 BLAKE2s
checksum remains an accidental-corruption check only for its volatile page
images; it is neither reused as an authentication mechanism nor changed by
this proposal.

## Page identity and allocation

- **Logical page ID:** nonzero `u64`, monotonically allocated and never
  reused. It identifies a data or overflow page for its lifetime.
- **Object version:** nonzero `u64`, starts at `1`, and increases whenever
  the same logical page ID is rewritten. Old versions remain in the append
  history but are not reachable from the latest committed catalog.
- **Physical record sequence:** nonzero `u64`, strictly contiguous across
  every appended record, including pages, catalog nodes, and commits.
- **Record ID:** nonzero `u64`, monotonically allocated for a logical
  key/value record and never reused. It is distinct from page ID.
- **Catalog object ID:** nonzero `u64` allocated from a separate monotonic
  counter. Catalog IDs and versions are not engine-visible record IDs.

A data or overflow page ID has an immutable page type. A newly allocated
page ID must be at least the parent's committed `next_page_id` and start at
version `1`. Rewriting a page still live in the parent state preserves its
ID and type and increments its version by exactly one; it may be rewritten at
most once in a transaction. An unchanged page retains both its version and
record offset. A removed page ID may not be reintroduced. Each catalog node
is a new ID at version `1`; a prior catalog object ID may not be reused.

A record ID identifies one logical key lineage. Replacing the value for an
existing key retains its record ID; deleting and later inserting that key
allocates a new ID. An ID that is not live in the parent commit may be used
only if it is at least the parent's `next_record_id`. A live record ID may
not change its key. These rules allow recovery to distinguish updates from
ID reuse by comparing adjacent committed graphs. A record ID may appear in
multiple historical page images as that same key lineage is copied or
rewritten, but it appears at most once in any one committed live graph.

Each `next_*_id` field is the **next allocatable ID**, not the highest issued
ID. The initial empty state has `next_record_id = next_page_id =
next_catalog_object_id = 1`. In a committed state each next-ID value is
nonzero and strictly greater than every corresponding ID observed in the
committed physical history and the current live graph. Counters must never
decrease between commits. IDs are allocated with checked increment; when
increment would overflow, that allocation is rejected before append. Thus
`u64::MAX` may be a valid exhausted next-ID value but is never itself
allocated. `next_catalog_object_id` applies only to catalog nodes; commit
identities come from the separate commit sequence.

Commit sequence, physical record sequence, and page-version increments also
use checked arithmetic. If any required next sequence/version cannot be
represented, reject the transaction before append; never wrap or reset it.

The committed commit record stores all three next-ID values. Counters become
durable only with the commit that publishes them. A failed or uncommitted
transaction consumes no committed identifiers. Recovery truncates
uncommitted tail records before future writes, so their identifiers may be
reused only after those records are removed from the file. Page IDs are
unique over their entire committed history; record IDs may recur only in
successive COW versions of the same logical record and may never identify
different keys within one committed state.

Physical file offsets are not logical page IDs. There is no physical-slot
reuse in the initial format. Deleting the last record from a page removes the
page from the committed catalog; the old bytes remain unreachable until an
explicit verified rewrite/compaction. Page IDs are not reclaimed. This
avoids stale-locator aliasing and makes the initial free-space policy
conservative.

Phase-1 `RecordId`, `page_id`, and `generation` remain volatile types with
their existing semantics. They are not written to v3 by assumption and are
not exposed through the public engine API.

## Data pages, slots, and free space

Data pages use a slotted layout. The slot directory starts at byte 64 and
grows forward. Each 12-byte slot is `(record_id: u64, offset: u16,
length: u16)`. Slots are strictly ordered by ascending record ID. Record
payloads are packed backward from byte 4,096, and `free_start` is exactly
`64 + 12 * slot_count`. `free_end` is the lowest payload offset; for an empty
page it is `4096`. The free region is `[free_start, free_end)`.

All arithmetic is checked. Payload ranges must be positive, in bounds,
nonoverlapping, gap-free, and exactly partition the packed region. Mutations
rebuild/compact the affected page image before append; the format does not
persist fragmentation, tombstones, or free-list offsets. If the record does
not fit, the page store allocates another page or an overflow chain.

The page store sees opaque record payload bytes. The engine's record codec
owns key/value meanings and validation. In-memory locators and the key index
are rebuilt from the committed page graph at open; no caller sees raw file
offsets or mutable page images.

## Record encoding and overflow records

The first v3 backend preserves the current v2 API limits: keys are 1 to
65,536 bytes; values are 0 to 16,777,216 bytes. Empty values remain valid.
The maximum serialized logical body is therefore 16,842,764 bytes:
`u32 key_length || u64 value_length || key || value`.

Each data-page slot already contains a `u64 record_id`. Its payload begins
with `u16 codec_version = 1` at offset 0, `u8 storage_kind` at offset 2, and
one zero reserved byte at offset 3:

- **Inline (`storage_kind = 0`):** offset 4 `u32 key_length`, offset 8
  `u64 value_length`, then key bytes followed by value bytes. The exact
  payload length is `16 + key_length + value_length` and must fit within
  4,020 bytes.
- **Overflow reference (`storage_kind = 1`):** offset 4 `u64
  logical_body_length`, offset 12 `u64 first_overflow_page_id`, and offset
  20 `u32 chunk_count`. The exact stub length is 24 bytes. The slot's record
  ID is the owner ID for the chain. Length, first page ID, and count must be
  nonzero and within the limits above.

Overflow pages have the common 64-byte header. Bytes 32–39 contain the
owning record ID, 40–43 the zero-based chunk index, 44–47 the chunk count,
48–55 the next overflow page ID (`0` only for the final chunk), 56–57 the
chunk length, and 58–63 zero reserved bytes. The chunk bytes start at offset
64 and are at most 4,032 bytes; all remaining bytes must be zero. The chain
contains the logical body encoding described above, in key-then-value order.
The final page's next ID is zero.

The overflow body begins with `u32 key_length` at offset 0 and
`u64 value_length` at offset 4, followed by key bytes and value bytes; its
exact length is `12 + key_length + value_length`. The declared stub length
must equal this value and be no greater than 16,842,764. Canonical chunking
uses `chunk_count = ceil(logical_body_length / 4,032)`; every non-final
chunk is exactly 4,032 bytes and the final chunk length is
`logical_body_length - 4,032 * (chunk_count - 1)`, in the range 1–4,032.
The maximum chain length is `ceil(16,842,764 / 4,032) = 4,178` pages.

The reader checks the owner ID, unique page IDs, sequential chunk indexes,
declared chunk count and total length, non-final/final link rules, page types,
and bounds. It rejects missing pages, repeated pages, cycles, wrong owners,
duplicate record IDs, excess chunks, malformed key/value lengths, and
trailing bytes. All overflow pages and the referencing data page are
published by the same commit.

Replacing or deleting a record rewrites the affected data page and, where
applicable, the full overflow chain and catalog path in staged COW state.
Unreferenced old overflow pages remain in the append history until
compaction. No partial chain is visible from a committed catalog.

## Catalog and committed root

A copy-on-write B+tree catalog maps each live logical data/overflow page ID
to its current physical record offset, object version, and page type. Catalog
nodes are encrypted 4,096-byte page images using record type `3`; catalog
object IDs use their separate allocator and every node has object version
`1`. Each changed catalog node is newly allocated, never updated in place.
Catalog nodes are not included in their own leaf mapping. Internal and leaf
entries are sorted by page ID; child references include offset, object ID,
and object version. A child reference must identify an aligned record before
the parent record, and the decoded child's type, identity, version, level,
and key range must match it.

Catalog entry arrays begin at byte 64 with no gap. `entry_count` is the number
of 32-byte entries, `lower_bound = 64 + 32 * entry_count`, and
`upper_bound = 4096`. Every byte in `[lower_bound, 4096)` must be zero.
Arithmetic is checked before conversion to `u16`.

- A **leaf** has `level = 0`, a zero first-child tuple, and 1–126 leaf
  entries. Each entry is
  `u64 page_id || u64 record_offset || u64 object_version || u16 page_type ||
  u16 zero || u32 zero`. Page IDs are strictly ascending; type is data or
  overflow.
- An **internal node** has `level > 0`, a nonzero first-child tuple, and
  1–126 separator entries, yielding 2–127 children. Each entry is
  `u64 separator_page_id || u64 child_offset || u64 child_object_id ||
  u64 child_version`. A separator is the smallest page ID in its right-hand
  child. The first child covers IDs below the first separator; each
  subsequent child covers IDs from its separator (inclusive) to the next
  separator (exclusive), with the final child unbounded above.
- All entries are strictly ordered; child key ranges must be nonempty and
  disjoint. A child reference must be nonzero, correctly aligned, earlier
  than its parent, and match the referenced record's type, object ID,
  version, and expected child level.
- Non-root nodes must be at least half full: leaves have 63–126 entries;
  internal nodes have 63–126 separators (64–127 children). A root leaf has
  1–126 entries; an internal root has 1–126 separators. A root with one child
  is invalid and must be collapsed before commit. The empty database has no
  root. Maximum root-to-leaf node count is 16. The v3 limit is
  `MAX_LIVE_PAGES = 2^32 - 1`; exceeding it is rejected before writes.

Catalog construction is bottom-up: all new child nodes are appended before
their parents. Splits, redistribution, merges, and root collapse produce a
valid tree meeting the occupancy rules before any bytes are appended.
Historical catalog nodes not reachable from a commit root are expected COW
history, not live catalog nodes. Within a committed root graph, every child
must be reached exactly once; duplicate references, cycles, or unreachable
children are invalid.

### Commit page

The commit envelope has type `4`, `object_id = commit_sequence`, and
`object_version = 1`. Its page header has type `4`, the same ID/version, and
the same commit sequence in the common header. Bytes 32–63 are zero. Commit
payload fields start at byte 64:

| Offset | Size | Meaning |
| --- | ---: | --- |
| 64 | 8 | Commit sequence; starts at 1 and increases by exactly one |
| 72 | 8 | Parent commit envelope offset; zero for the first commit |
| 80 | 8 | Parent commit sequence; zero for the first commit |
| 88 | 8 | Catalog root envelope offset; zero only for an empty root |
| 96 | 8 | Catalog root object ID; zero only for an empty root |
| 104 | 8 | Catalog root object version; zero only for an empty root |
| 112 | 8 | Next allocatable record ID |
| 120 | 8 | Next allocatable logical page ID |
| 128 | 8 | Next allocatable catalog object ID |
| 136 | 8 | Live logical record count |
| 144 | 8 | Live data-plus-overflow page count |
| 152–4095 | — | Must be all zero |

The commit header, payload sequence, commit envelope object ID, and commit
sequence in the page header must all agree. Its physical record sequence is
the sequence of the final record in that transaction. The first commit has
zero parent fields; each later commit must point to the immediately preceding
commit envelope and sequence. A zero root tuple is valid iff both live counts
are zero. A nonzero root tuple is valid iff both counts are consistent with
the traversed graph.

The empty initial database is header-only. It has commit sequence `0`, no
commit envelope, root fields zero, all next-ID counters equal to `1`, and
committed end offset `96`. An empty write batch and a batch that causes no
logical state change append nothing. The first state-changing transaction is
commit sequence `1`, with zero parent offset and sequence.

The key/value index remains an in-memory engine structure rebuilt from
validated live records. It is not an independent persistent authority. On
open, duplicate keys, duplicate record IDs, malformed records, or index/page
count mismatch fail recovery. Whether a future on-disk key index is needed
for startup performance is a separate architecture decision.

## Transactional writes and durability

Only one writer is supported. Before touching the file, the transaction layer
validates the full batch and stages all affected records, page images,
overflow chains, catalog path copies, and allocation counters in detached
state. It must not publish the staged engine index or page locators early.

The v3 commit sequence is:

1. Hold the exclusive file lock. Confirm the handle is healthy and positioned
   at the end of the last committed record.
2. Validate and serialize the complete logical transaction; construct all
   replacement pages and the new catalog root in memory. Reject all size,
   identifier, and reference errors before append.
3. Append encrypted data/overflow page records and the copy-on-write catalog
   records. Record sequence numbers and AAD offsets are assigned from the
   append position.
4. Call `sync_all` after all page and catalog records are written. No commit
   is valid unless this sync succeeds.
5. Append one encrypted commit record referencing the new root and all
   committed counters.
6. Call `sync_all` again. **Only after this succeeds** may the engine publish
   the new in-memory index/locators and report success.

Any write or sync failure after append begins leaves the outcome uncertain.
The handle is poisoned and must reject further writes; close and reopen to
recover. The caller may observe an error even when a complete authenticated
commit reached storage. On reopen, a valid commit record is authoritative.
This is the standard uncertain-commit result, not a success-shaped fallback.

`write_all` is not assumed atomic: an error can follow a partial append. Any
append or `sync_all` error poisons the open handle. A failed operation does
not continue appending at the possibly partial tail. On reopen, only the
recovery algorithm below may truncate it.

Creation must use exclusive create-new semantics, write the complete header,
and sync the file before returning a usable handle. The implementation must
also synchronize the containing directory using a platform-specific
primitive before claiming the new filename survives power loss. If that
primitive is unsupported or fails, creation returns an error and does not
claim a durable filename. It attempts to remove the newly created file and
synchronize the directory; cleanup failures are surfaced with the original
failure. Since a fully written header-only file is a valid empty database, a
crash or failed cleanup can leave an empty database even though the caller
did not receive success. This is an uncertain create outcome; callers must
check the destination before retrying and creation must never overwrite it.

Recovery truncation uses `set_len(last_committed_end)` followed by
`sync_all`. If either step fails, open fails and the handle is not exposed.
Truncation does not change the directory entry. Backup, migration, restore,
compaction, and rekey publication may use rename only after a separate
platform-specific specification has defined no-overwrite semantics and
parent-directory synchronization.

The logical protocol guarantees old-or-new committed state only under the
following stated assumption: the platform and storage device honor completed
file synchronization and ordering for the database file. This proposal does
not yet enumerate supported OS/filesystem/device combinations and makes no
power-loss claim for creation, rename publication, directory metadata, or
hardware that violates flush semantics. That platform matrix is a mandatory
implementation/release gate; it must be completed before claiming durability
on a platform.

## Recovery behavior

Recovery starts with `committed_end = 96`, previous commit sequence/offset
`0/0`, expected physical record sequence `1`, and initial next-ID counters
all `1`. At each offset, it first computes the remaining file length:

- If fewer than 56 bytes remain, inspect every complete field present in
  this strict envelope prefix. Any fully present invalid field (for example
  a non-4112 ciphertext length, unknown type, nonzero flags/reserved bytes,
  wrong record sequence, zero object ID, or zero object version) is fatal.
  If all fully present fields are valid and the missing suffix is only an
  incomplete envelope, this is a torn tail.
- If at least 56 but fewer than 4,168 bytes remain, the complete envelope
  must be valid in full. The ciphertext is physically incomplete, so this is
  a torn tail.
- If at least 4,168 bytes remain, the record is complete. Any invalid field,
  authentication failure, or malformed plaintext is fatal, including after
  the last valid commit.

For each complete record, the scanner performs these steps in order:

1. Validate the fixed envelope length, known type, zero flags/reserved bytes,
   expected physical record sequence, file-relative alignment, and checked
   offset arithmetic. Record sequence must equal
   `1 + (offset - 96) / 4168`.
2. Authenticate and decrypt the full 4,096-byte image using the header,
   envelope, and exact file offset as AAD. Any AEAD failure is fatal,
   regardless of whether that record would be reachable.
3. Validate the common page header and all local type-specific structure.
   For data pages this includes slots and inline/overflow descriptor codecs;
   for overflow pages, chunk fields and zero padding; for catalog pages,
   bounds, ordering, separator values, and child-reference scalar rules
   (nonzero IDs/versions, aligned offsets before the parent); for commit
   pages, all canonical identity fields and reserved bytes. Local validation
   does not imply that references form a valid committed graph. A malformed
   complete page is fatal even if it is an orphan.
4. For a non-commit record, require its page-header commit sequence to equal
   `previous_commit_sequence + 1`; validate object identity/version
   transitions and retain metadata for this pending transaction. In a
   transaction, a page ID may be written at most once. Do not publish it.
5. For a commit record, require its sequence to equal the previous commit
   sequence plus one, its parent offset/sequence to match the immediately
   previous commit, and all pending records to belong to this transaction.
   Validate its root graph by the algorithm below and verify counter
   transitions and live counts. A complete authenticated commit with an
   invalid payload, parent, or graph is fatal; it is never ignored as an
   orphan.
6. Only after every check succeeds, advance `committed_end` to the byte after
   this commit, save its root/counters and live record/page maps, and clear
   pending transaction metadata.

At EOF, valid complete non-commit records after `committed_end` are
uncommitted orphans. A final incomplete envelope/record is a torn tail.
Either case is truncated to `committed_end` and synchronized; this discards
any valid orphan records preceding a partial tail. EOF exactly at
`committed_end` requires no repair. A complete record failing framing,
authentication, sequence, local structure, or commit-graph validation is
fatal and is never truncated, even when it follows the latest valid commit.

For orphan records, local validation is mandatory, but external references
are not required to resolve: a crashed transaction can have written a valid
overflow stub or catalog child before all referenced records were appended.
Such locally valid records are discarded only because no authenticated
commit publishes them. A complete authenticated commit is different: every
external reference in its graph must resolve and pass full validation, or
open fails without falling back to the previous commit.

The scanner does not skip records or resume after corruption. If truncation
or its `sync_all` fails, open fails and no database handle is returned. After
successful truncation, the next physical record sequence is derived from the
last committed record ordinal, so sequence numbers belonging only to removed
orphans may be reused.

### Committed graph validation

For every complete commit, validate its referenced state iteratively before
accepting the commit:

1. Require either an all-zero root tuple and zero live counts, or a valid
   nonzero catalog root tuple. Root offset must be aligned, in the already
   written prefix, and identify an authenticated catalog record with the
   expected object ID/version.
2. Traverse the catalog from the root with an explicit stack and a visited
   set. Enforce maximum depth 16; reject cycles, duplicate node references,
   repeated catalog IDs, wrong child levels, invalid separator ranges,
   under/over-occupancy, and child offsets that are not earlier than their
   parent.
3. Collect every leaf mapping exactly once. Require unique logical page IDs,
   page types limited to data/overflow, page offsets aligned and earlier
   than the committing record, and envelope/page identity, type, version,
   and `page_commit_sequence <= this_commit_sequence` to match the leaf tuple.
   Leaf record offsets must point to a complete physical record, never into
   the header, envelope, or ciphertext.
4. Validate every mapped data page. Require at least one slot, ascending
   unique record IDs, valid inline or overflow-reference codecs, and globally
   unique live record IDs and keys. Decode key/value lengths with checked
   arithmetic; reject duplicate keys.
5. For each overflow reference, follow exactly `chunk_count` mappings from
   `first_overflow_page_id`. Require each page to be an overflow page with
   the same owner, expected zero-based index and count, no repeated page ID,
   exact next-link semantics, and a concatenated byte count equal to the
   declared body length. Each overflow page must be consumed by exactly one
   record chain.
6. Require every catalog leaf mapping to be consumed exactly once by a live
   data page or overflow chain. Empty data pages, unreferenced live overflow
   pages, duplicate page mappings, and extra page types are invalid. Historical
   records outside the current catalog are expected append-only history and
   are not part of this committed graph. In addition, every data/overflow
   record and every catalog node appended for the pending transaction must
   be reachable exactly once from this commit's root. The writer must not
   append staged pages or catalog nodes that are not used by the final state.
7. Require the number of collected live records to equal `live_record_count`
   and the number of leaf mappings to equal `live_page_count`, which includes
   data and overflow pages but excludes catalog nodes.
8. Require all next-ID counters to be nonzero, not less than their values in
   the parent commit, and strictly greater than the greatest corresponding
   ID observed in committed history through this commit. Require live IDs to
   be below those counters. Record IDs repeated across historical COW images
   are permitted; duplicate IDs in the live graph are not.
9. Compare the new live graph to the immediately preceding committed graph.
   A page ID present in both must keep its type; an unchanged page keeps the
   same offset/version, and a rewritten page has a new record in this commit
   with exactly the prior version plus one. A page absent from the parent may
   appear only with an ID at least the parent's `next_page_id` and version
   `1`; a removed page ID cannot reappear. A record ID present in both states
   must keep its key. A record ID absent from the parent may appear only at
   or above the parent's `next_record_id`. This rejects reuse of deleted
   record IDs and stale page incarnations. New catalog nodes must have IDs at
   or above the parent's `next_catalog_object_id` and version `1`; catalog
   nodes already present in prior history may be referenced without rewriting.

The engine index and storage locators are constructed only from this validated
graph. Any mismatch fails open before state becomes visible. A valid old
database copy or truncation exactly at an earlier valid commit cannot be
distinguished from the current state without an external trusted anti-rollback
anchor.

Recovery is idempotent. It scans the complete append history on open, so
startup is O(file size), plus validation of each committed root graph.
Verified copy/compaction and bounded checkpointing are future work and must
not mutate the source file in place.

## Integrity and cryptographic boundaries

Authenticated encryption and structural checks have distinct purposes:

- **XChaCha20-Poly1305 AEAD** is the cryptographic authenticity and
  confidentiality boundary for every page, catalog node, and commit record.
  The authenticated data binds the database header, record type, record
  sequence, object identity/version, nonce, length, and physical file offset.
- **Structural validation** checks page magic/version, reserved fields,
  slot/free-space bounds, record encoding, IDs, tree ordering, overflow
  chains, counters, and commit references after successful decryption.
- **No unkeyed checksum authenticates v3 records.** Hashes or checksums added
  for diagnostics must be explicitly described as non-authenticating.

All record and verifier nonces are generated independently with the OS CSPRNG
and are 192-bit XChaCha20 nonces. No deterministic nonce derivation or
page-ID-only nonce scheme is allowed. A fresh nonce is required for every
record encryption, including rewrites and copies. The design accepts the
negligible collision probability of random 192-bit nonces; it does not claim
mathematical uniqueness. If the key/nonce policy changes, it requires a new
format or profile and review.

The design uses one passphrase-derived data key for the database, as v2 does.
Rotation creates and verifies a new encrypted copy with a new salt/key and
fresh nonces; it never re-encrypts the open source in place. Old backups and
copies remain usable with their old key. Key recovery and revocation are not
provided. Key wrapping, separate random data keys, multi-key epochs, and
hardware key storage are not silently implied by this proposal.

AEAD does not prevent replay of a valid older page within a valid old root,
replacement of the whole database by an older valid copy, or truncation at a
previous valid commit. Current design relies on committed root references and
authenticated AAD to detect inconsistent page transplant, but does not claim
anti-rollback protection.

## Versioning, compatibility, and migration

Container v3, page-image v1, record-codec v1, and catalog-node encoding are
separately identified and validated. Container v2 behavior, header, frame
encoding, write path, recovery, backup, and restore remain unchanged. The v3
reader rejects unknown versions rather than guessing. Page-image v1 in the
volatile Phase-1 module is not thereby a persistent v3 contract.

There is no automatic v2-to-v3 conversion and no in-place upgrade. A future
migration operation must:

1. Open and fully verify the v2 source with the existing v2 code.
2. Require an absent destination and create a distinct v3 file.
3. Copy the logical key/value contents through the v3 codec, including
   overflow pages, using an explicit v3 passphrase.
4. Sync, close/reopen, authenticate, recover, and compare the logical
   destination contents against the source before reporting success.
5. Leave the v2 source unchanged on success and failure.

On ordinary errors, remove the incomplete destination if safe. A process
crash may leave a partial destination; it must not be accepted as a valid
database, and retry behavior must be explicit rather than silently
overwriting it. Atomic publication/rename and parent-directory durability
need platform-specific design before a migration API is implemented.

Backups, restore, verification, compaction, and rekeying must dispatch by
explicit format version. V3 restore must validate the commit chain and full
reachable graph in a new destination. A v2 backup is not a v3 page snapshot.

## Testing and implementation gates

This design has not been implemented or tested. Tests must be additive; do
not remove or weaken existing v2, Phase-1, or integration tests.

Required validation before a persistent-page release includes:

- Golden-byte and round-trip tests for the v3 header, record envelope,
  plaintext page images, catalog nodes, commit records, and overflow codecs.
- Boundary tests for page capacity, empty values, maximum key/value sizes,
  exact overflow chunk boundaries, ID exhaustion, unknown flags/versions,
  reserved bytes, and checked arithmetic.
- Parser fuzz targets for arbitrary/truncated page images, envelopes,
  catalog trees, commits, record codecs, and overflow chains. Fuzzing must
  demonstrate no panics, out-of-bounds access, or unbounded allocation.
- Reproducible model-based random operation sequences with persisted
  close/reopen points, comparing reads and scans to a simple reference model.
  A rejected batch must preserve records, IDs, pages, roots, and counters.
- Fault injection before/during/after each append and each `sync_all`,
  including page, catalog, commit, file creation, migration, backup, and
  restore steps. After every injected fault, reopen must yield the complete
  old or complete new committed state, never a mixture.
- Corruption tests for every header/envelope/page/catalog/commit/overflow
  field, AEAD tag, nonce, AAD-bound identity, physical offset, and truncation
  boundary. Complete invalid records must fail rather than be repaired as a
  torn tail.
- Compatibility tests proving existing v2 behavior and Phase-1 volatile
  manager behavior remain unchanged; explicit migration tests must preserve
  the source and verify the destination.
- Platform-specific durability and locking tests for every supported OS and
  filesystem claim.

The specialist planning results were collected from RLD Architect, Storage,
Engine, Recovery, Crypto, and Testing. Their reviews made no file or
implementation changes.

## Independent review outcome

The RLD Auditor reviewed the initial proposal and returned **NO-GO**. The
review accepted the append-only COW direction, AEAD/AAD boundary, random
192-bit nonces, and explicit v2/v3 separation, but found the commit layout,
catalog layout, recovery classification, counter invariants, committed-graph
validation, and platform durability rules insufficiently specified.
Migration, backup, restore, compaction, and rekey publication also require
separate implementation specifications.

This revision adds exact commit offsets and identities, catalog capacities
and separator semantics, ID and page-version transitions, committed-graph
validation, byte-level recovery classification, and explicit platform
durability limits.

The second independent review remained **NO-GO** because platform
durability, copy-family operations, and resource bounds were not yet
normatively specified. Separate gate documents were added for those areas.
The third review found two remaining blocking design corrections:

- the resource limits had inconsistent arithmetic for the 16 TiB ceiling;
- copy/restore retry could accept an unrelated valid destination.

Those corrections are now reflected in [v3-resource-limits.md](./v3-resource-limits.md)
and [v3-copy-operation-protocol.md](./v3-copy-operation-protocol.md).
The platform and copy-operation documents remain subject to independent
review. **No implementation may begin until the revised gates receive a
clear GO.**

## Explicit non-goals and remaining approval items

This proposal does not implement persistent pages, integrate the engine,
change v2, change the Phase-1 page manager, add a service/API, or approve
production or sensitive-data use.

Before implementation approval, the independent Auditor and project owner
must accept or request changes to at least:

- COW append-only protocol and exact commit/recovery rules;
- cleartext metadata exposure and the random-nonce policy;
- full-history scan cost and future compaction/checkpoint strategy;
- overflow page and catalog layouts and their bounded validation;
- platform durability assumptions, especially directory metadata;
- explicit migration and backup/restore behavior;
- lack of external anti-rollback protection.
- separate crash/retry specifications for migration, backup, restore,
  compaction, and rekeying.
- an explicit file-size and recovery-memory budget. The page-count ceiling
  alone is not a resource budget; parsers must never allocate from unchecked
  file-declared lengths, and runtime limits must be set before implementation.

Any change to these wire-format decisions after implementation starts requires
an updated design review and a new format version if it changes persisted
bytes or semantics.
