# V3 Resource and Recovery Limits

## Status

**Project status: Beta.**

**Normative gate for persistent v3 parsing and recovery.**

The persistent v3 proposal is not implemented and has not received independent
approval. A crate-internal codec foundation and focused codec tests exist, but
there is no persistent V3 I/O, recovery, public engine integration, or copy
operation implementation.

## Fixed wire limits

The crate-internal v3 codec foundation and its fixed-format parser types use
these limits. They do not establish a persistent v3 implementation or parser:

| Resource | Limit |
| --- | ---: |
| Container header | 96 bytes |
| Record envelope | 56 bytes |
| Plaintext page | 4,096 bytes |
| Physical record | 4,168 bytes |
| Inline key | 65,536 bytes |
| Inline value | 16,777,216 bytes |
| Maximum logical record body | 16,842,764 bytes |
| Overflow chain | 4,178 pages |
| Live pages | 2^32 - 1 |
| Catalog depth | 16 nodes |
| Catalog leaf/internal entries | 126 per node |
| Maximum transaction mutations | 100,000 |
| Maximum staged page records | 1,000,000 |
| Maximum staged catalog records | 2,000,000 |

The limits are rejection limits, not targets. `MAX_LIVE_PAGES` is not an
implementation target and must never be used to preallocate arrays or maps.

## Runtime file limits

Before opening or appending, validate against these exact limits:

- canonical maximum v3 file size: `17,592,186,044,416` bytes = 16 TiB;
- canonical maximum complete record count:
  `(MAX_V3_FILE_SIZE - 96) / 4168 = 4,220,774,002` records;
- canonical maximum aligned v3 file size:
  `96 + (4,220,774,002 * 4168) = 17,592,186,040,432` bytes;
- maximum trailing torn-tail bytes: `3984` bytes below another record boundary;
- maximum committed records in one recovery graph: 2,000,000;
- maximum pending (uncommitted) records after the last commit: 100,000;
- maximum commit chain: 1,000,000 commits;
- maximum resident bytes for recovery validation: 1 GiB;
- maximum allocation for one decoded page or object: 4,096 bytes;
- maximum allocation for one logical key/value body: 16,842,764 bytes;
- maximum allocation for key/value decode output: 16,777,216 bytes plus key
  and codec overhead within the stated body limit;
- maximum catalog traversal stack: 16 entries plus 128 frames of work;
- maximum graph visited set: 2,000,000 entries.

Recovery must reject a file or transaction before allocation if the
metadata, file size, offset, or remaining work would exceed these limits.

File-size constants must be `u64` and checked by subtraction and
multiplication. The canonical constants are:

- `MAX_V3_FILE_SIZE = 16 * 1024 * 1024 * 1024 * 1024`;
- `MAX_COMPLETE_RECORD_COUNT =
  (MAX_V3_FILE_SIZE - 96) / 4168`;
- `MAX_ALIGNED_V3_FILE_SIZE =
  96 + (MAX_COMPLETE_RECORD_COUNT * 4168)`;
- `MAX_TORN_SUFFIX = MAX_V3_FILE_SIZE - MAX_ALIGNED_V3_FILE_SIZE`.

`MAX_COMPLETE_RECORD_COUNT` must be exactly `4,220,774,002`,
`MAX_ALIGNED_V3_FILE_SIZE` exactly `17,592,186,040,432`, and
`MAX_TORN_SUFFIX` exactly `3984`. A record count must be derived from file
size as `(file_size - 96) / 4168` only after rejecting file sizes below 96
and above the canonical maximum. It must never be trusted from cleartext
metadata.

## Allocation rules

The parser must not allocate based on a user-controlled, file-controlled, or
decryptable field without a prior maximum check. Specifically:

- fixed page types require fixed 4,096-byte allocations;
- catalog entry counts are checked against 126 before indexing;
- record and page counters are checked before increment;
- overflow chain size is checked before page traversal;
- key/value body size is checked before copying or concatenating;
- commit/live counts are checked against the configured live-record/page
  limits before graph traversal;
- temporary collection growth is checked by a remaining-resource budget.

On resource rejection, return a controlled `InvalidData` or `InvalidInput`
error. Never continue parsing, truncate on resource exhaustion, or emit a
success-shaped fallback.

## Transaction resource budget

Before a transaction is appended:

- validate mutation count against 100,000;
- stage at most 1,000,000 data/overflow/page records;
- stage at most 2,000,000 catalog records;
- reject staged encrypted plaintext total if it exceeds the current file
  limit minus the existing file size;
- reject final file offset, commit sequence, physical record sequence,
  page ID, record ID, catalog ID, and page versions on overflow;
- reject mutations whose resulting logical body exceeds 16,842,764 bytes;
- reject overflow chains above 4,178 pages;
- reject live-page growth above `MAX_LIVE_PAGES`;
- reject live-record growth above 2^32 - 1.

If an operation or resource check fails, no bytes are appended and no staged
ID or in-memory state is published.

## Recovery resource budget

At open:

1. derive file length and aligned record count with checked arithmetic;
2. reject file size above 16 TiB;
3. reject complete record count above 4,220,774,002;
4. reject more than 100,000 complete or incomplete uncommitted records after
   the last commit;
5. reject more than 1,000,000 commits;
6. bound graph traversals to 16 catalog depth and 2,000,000 visited pages;
7. bound resident memory to 1 GiB;
8. decrypt and validate only one current record or fixed page at a time;
9. do not construct the full engine index before every committed graph and
   overflow constraint passes.

Recovery may stream through the append history. It may retain the selected
commit/root and live key/value index, but it must not retain every decrypted
plaintext page as an unbounded in-memory copy.

Any budget exceeded is fatal and must not be repaired or truncated.
