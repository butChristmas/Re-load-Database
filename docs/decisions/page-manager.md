# Page Manager: Phase 1 Decision

## Status and scope

Phase 1 implementation and focused tests are complete for a standalone,
volatile component only. This decision does not add pages to the on-disk
database and does not change storage format v2.
The existing encrypted journal remains the only durable source of truth.
The Engine's key/value index remains authoritative; this component stores
opaque serialized record bytes and maps volatile `RecordId` values to page
slots only.

The page manager must not open files, choose file offsets, encrypt data, make
nonces, define journal frames, sync storage, or repair journal tails. No
`Database` API will expose it in this phase. Its IDs and contents are lost on
process exit and must never be treated as durable identifiers.

## Page layout

Each logical page image is exactly 4,096 bytes. All integer fields are
unsigned little-endian. The fixed 64-byte header is:

| Offset | Size | Meaning |
| --- | ---: | --- |
| 0 | 4 | Magic `RPGP` |
| 4 | 2 | Page-image version (`1`) |
| 6 | 2 | Flags; must be zero |
| 8 | 8 | Nonzero logical page ID |
| 16 | 8 | Nonzero page generation |
| 24 | 2 | Slot count |
| 26 | 2 | First byte after the slot directory (`free_start`) |
| 28 | 2 | First byte of packed record payload (`free_end`) |
| 30 | 2 | Reserved; must be zero |
| 32 | 32 | BLAKE2s-256 page checksum |

For checksum calculation, set bytes 32–63 to zero and hash exactly the
concatenation `b"Re-load page image v1" || image[0..4096]` with BLAKE2s-256.
There is no separator, length prefix, or NUL terminator. It detects accidental
corruption; it is unkeyed and is not an authenticity or security boundary.
When pages are persisted in a future format, the outer authenticated
encryption must protect the complete page image and its identifying metadata.

Each 12-byte slot is `(record_id: u64, offset: u16, length: u16)`. The slot
directory grows forward from byte 64 and
`free_start = 64 + 12 * slot_count`, calculated with checked arithmetic.
`free_end` is the lowest byte offset occupied by payload; for an empty page it
is exactly 4,096. Payload slot ranges must partition `[free_end, 4096)` with no overlap or gaps. Each payload has a
positive length, and its exclusive end is calculated with checked arithmetic.
The free region is `[free_start, free_end)`; the page is full when
`free_start == free_end`. Reject `free_start > free_end`. The slot count must
leave room for at least one payload byte on a nonempty page.

The slot directory is ordered by ascending record ID. On every mutation,
payloads are compacted and packed backward from offset 4,096 in ascending
record-ID order; the resulting lowest offset becomes `free_end`. A page may
contain several records. A record is opaque, nonempty bytes; its maximum size
is 4,020 bytes (page size minus header and one slot). Larger records are
rejected with `InvalidInput`; overflow pages are explicitly deferred until
their transaction and persistence design.

## Volatile API and atomicity

The crate-internal manager API is:

```rust
pub(crate) struct RecordId(u64);
pub(crate) enum RecordMutation {
    Insert(Vec<u8>),
    Replace { id: RecordId, bytes: Vec<u8> },
    Delete { id: RecordId },
}
pub(crate) struct PageManager;

impl PageManager {
    pub(crate) fn new() -> Self;
    pub(crate) fn apply_batch(
        &mut self,
        changes: &[RecordMutation],
    ) -> io::Result<Vec<RecordId>>;
    pub(crate) fn read(&self, id: RecordId) -> io::Result<&[u8]>;
    pub(crate) fn verify(&self) -> io::Result<()>;
}
```

Record IDs are `Copy + Clone + Eq + Hash`, with `1` as the first issued ID.
`apply_batch` applies changes in order to detached staged state and publishes
only after all operations and invariants pass. Insert IDs are returned in
insert order. A failure leaves every prior record and mapping unchanged.
Repeated replacement is applied in order; delete followed by replace of the
same ID fails the whole batch. Record IDs are monotonically increasing,
checked before allocation, and never reused during a manager lifetime. If a
next ID cannot be incremented without overflow, reject the allocation before
publishing any state; ID exhaustion returns `InvalidData`. A failed batch
publishes neither allocated pages nor consumed record IDs. A deleted or
unknown ID returns `NotFound`; IDs are invalid after manager destruction.

Logical page IDs begin at `1`, are monotonically allocated and never reused.
Page generations begin at `1` and increase with checked arithmetic whenever
an empty physical page slot is reused. A page's ID and generation do not
change for inserts, replacements, deletions that leave it nonempty, or slot
compaction. Deleting its last record frees that physical slot and invalidates
the old page ID/generation pair. The next allocation of that physical slot
gets a new logical page ID and incremented generation. Page-ID or generation
exhaustion returns `InvalidData`. Each record locator must match the exact
current page ID and generation, as well as its slot record ID.

Reads return immutable views. Page compaction, slot movement, locator updates,
and allocation changes happen only in staged state. No fallible work may
remain after staged state is published.

## Validation and errors

Page image parsing and `verify` reject:

- image sizes other than 4,096 bytes;
- bad magic, unsupported version, unknown flags, zero IDs/generations, or
  nonzero reserved fields;
- a checksum mismatch;
- a `free_start` value other than checked `64 + 12 * slot_count`, or
  `free_start > free_end`, `free_end > 4096`, a slot count leaving no room
  for payload, or invalid empty-page bounds;
- empty, duplicate, or zero record IDs;
- slot ranges that overflow, overlap, leave the packed payload region, or
  disagree with `free_end`;
- duplicate page IDs, duplicate live record IDs, invalid locators, or mismatch
  between page slots and manager allocation state.

Malformed external record inputs and oversized records return `InvalidInput`.
Malformed page images and internal consistency failures return `InvalidData`.
Missing or deleted record IDs return `NotFound`. Errors do not repair,
truncate, skip, or partially publish page state.

## Relationship to v2, transactions, and recovery

This component is intentionally not wired into the engine or journal in
phase 1. Connecting a second authoritative in-memory representation without
coordinating journal commit and index publication would risk divergence.
Journal v2 continues to store and recover its current operation encoding
unchanged. Its torn-tail behavior remains exclusively a journal concern.

Persisting page images, mapping existing v2 records to pages, using page IDs
across restarts, overflow records, or replacing the current engine index
requires a separate architecture decision and a versioned storage-format
design. No v2 frame is to be reinterpreted as a page.

## Review outcome

The independent RLD Auditor reviewed the phase-1 design and implementation
and returned **GO for the standalone volatile component only**. This is not
approval for persistence, integration with v2, sensitive data, or production
use. The fixed BLAKE2s checksum test vector was independently computed using
Node.js `crypto.createHash("blake2s256")` over the documented domain bytes and
a zero-checksum page image.

## Implementation and verification phases

1. Implement fixed-size page image encoding, checked parsing, slotted record
   operations, and page checksum without filesystem access.
2. Implement the volatile page manager, free-space reuse, monotonic record
   IDs, staged atomic batches, and consistency verification.
3. Add focused tests for invalid image sizes, header/checksum corruption,
   bounds/overlap, invalid record sizes, stale IDs, allocation reuse,
   batch rollback, and page/manager invariant mismatches.
4. Obtain an independent RLD Auditor review; resolve critical findings before
   calling the component complete. **Complete for volatile phase 1 only.**
5. Document exact implementation status and limitations; run formatting,
   check, tests, and Clippy. **Complete for volatile phase 1 only.**
