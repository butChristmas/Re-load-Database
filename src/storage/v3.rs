use std::collections::BTreeMap;
use std::io;

use zeroize::Zeroizing;

use crate::crypto::{decrypt, encrypt, DataKey, NONCE_LEN, TAG_LEN};

pub(crate) const CONTAINER_MAGIC: &[u8; 8] = b"RLOADDB\0";
pub(crate) const CONTAINER_VERSION: u16 = 3;
pub(crate) const HEADER_LEN: usize = 96;
pub(crate) const ENVELOPE_LEN: usize = 56;
pub(crate) const PAGE_SIZE: usize = 4096;
pub(crate) const CIPHERTEXT_LEN: usize = PAGE_SIZE + TAG_LEN;
pub(crate) const RECORD_LEN: usize = ENVELOPE_LEN + CIPHERTEXT_LEN;
pub(crate) const MAX_V3_FILE_SIZE: u64 = 16 * 1024 * 1024 * 1024 * 1024;
pub(crate) const MAX_COMPLETE_RECORD_COUNT: u64 =
    (MAX_V3_FILE_SIZE - HEADER_LEN as u64) / RECORD_LEN as u64;
pub(crate) const MAX_ALIGNED_V3_FILE_SIZE: u64 =
    HEADER_LEN as u64 + MAX_COMPLETE_RECORD_COUNT * RECORD_LEN as u64;
pub(crate) const MAX_TORN_SUFFIX: u64 = MAX_V3_FILE_SIZE - MAX_ALIGNED_V3_FILE_SIZE;
pub(crate) const MAX_KEY_LEN: usize = 65_536;
pub(crate) const MAX_VALUE_LEN: usize = 16_777_216;
pub(crate) const MAX_LOGICAL_BODY_LEN: usize = 16_842_764;
pub(crate) const OVERFLOW_CHUNK_SIZE: usize = 4032;
pub(crate) const MAX_OVERFLOW_PAGES: usize = 4178;
pub(crate) const MAX_TRANSACTION_MUTATIONS: usize = 100_000;
pub(crate) const INLINE_PAYLOAD_LIMIT: usize = 4020;
pub(crate) const MAX_CATALOG_ENTRIES: usize = 126;

pub(crate) const PAGE_MAGIC: &[u8; 4] = b"RPG3";
pub(crate) const PAGE_VERSION: u16 = 1;

pub(crate) type Header = [u8; HEADER_LEN];
pub(crate) type Envelope = [u8; ENVELOPE_LEN];
pub(crate) type PageImage = [u8; PAGE_SIZE];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum RecordType {
    Data = 1,
    Overflow = 2,
    Catalog = 3,
    Commit = 4,
}

impl RecordType {
    fn from_byte(value: u8) -> io::Result<Self> {
        match value {
            1 => Ok(Self::Data),
            2 => Ok(Self::Overflow),
            3 => Ok(Self::Catalog),
            4 => Ok(Self::Commit),
            _ => Err(invalid_data("unknown v3 record type")),
        }
    }

    fn page_type(self) -> u8 {
        self as u8
    }
}

pub(crate) fn make_header(password: &str) -> io::Result<(Header, DataKey)> {
    let mut header = [0u8; HEADER_LEN];
    header[..8].copy_from_slice(CONTAINER_MAGIC);
    header[8..10].copy_from_slice(&CONTAINER_VERSION.to_le_bytes());
    header[10..12].copy_from_slice(&(HEADER_LEN as u16).to_le_bytes());
    header[12..14].copy_from_slice(&1u16.to_le_bytes());
    header[14..16].copy_from_slice(&1u16.to_le_bytes());
    header[16..20].copy_from_slice(&(PAGE_SIZE as u32).to_le_bytes());
    getrandom::fill(&mut header[24..40]).map_err(io::Error::other)?;
    getrandom::fill(&mut header[40..56]).map_err(io::Error::other)?;
    getrandom::fill(&mut header[56..80]).map_err(io::Error::other)?;

    let key = DataKey::derive(password, &header[40..56])?;
    let nonce: [u8; NONCE_LEN] = header[56..80]
        .try_into()
        .map_err(|_| invalid_data("invalid v3 verifier nonce"))?;
    let tag = encrypt(&key, &nonce, &header[..80], &[])?;
    if tag.len() != TAG_LEN {
        return Err(io::Error::other("unexpected v3 verifier tag length"));
    }
    header[80..96].copy_from_slice(&tag);
    Ok((header, key))
}

pub(crate) fn read_header(file_header: &[u8], password: &str) -> io::Result<DataKey> {
    let header: Header = file_header
        .try_into()
        .map_err(|_| invalid_data("v3 header must be exactly 96 bytes"))?;
    validate_header(&header, password)
}

pub(crate) fn validate_header(header: &Header, password: &str) -> io::Result<DataKey> {
    if &header[..8] != CONTAINER_MAGIC {
        return Err(invalid_data("invalid v3 container magic"));
    }
    if u16::from_le_bytes([header[8], header[9]]) != CONTAINER_VERSION {
        return Err(invalid_data("unsupported v3 container version"));
    }
    if u16::from_le_bytes([header[10], header[11]]) as usize != HEADER_LEN {
        return Err(invalid_data("invalid v3 header length"));
    }
    if u16::from_le_bytes([header[12], header[13]]) != 1 {
        return Err(invalid_data("unsupported v3 cipher suite"));
    }
    if u16::from_le_bytes([header[14], header[15]]) != 1 {
        return Err(invalid_data("unsupported v3 KDF profile"));
    }
    if u32::from_le_bytes([header[16], header[17], header[18], header[19]]) as usize != PAGE_SIZE {
        return Err(invalid_data("invalid v3 page size"));
    }
    if u32::from_le_bytes([header[20], header[21], header[22], header[23]]) != 0 {
        return Err(invalid_data("v3 reserved header bytes must be zero"));
    }

    let key = DataKey::derive(password, &header[40..56])?;
    let nonce: [u8; NONCE_LEN] = header[56..80]
        .try_into()
        .map_err(|_| invalid_data("invalid v3 verifier nonce"))?;
    let plaintext = decrypt(&key, &nonce, &header[..80], &header[80..96])?;
    if !plaintext.is_empty() {
        return Err(invalid_data("invalid v3 header verifier"));
    }
    Ok(key)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RecordEnvelope {
    pub(crate) record_type: RecordType,
    pub(crate) record_sequence: u64,
    pub(crate) object_id: u64,
    pub(crate) object_version: u64,
    pub(crate) nonce: [u8; NONCE_LEN],
}

impl RecordEnvelope {
    pub(crate) fn encode(
        record_type: RecordType,
        record_sequence: u64,
        object_id: u64,
        object_version: u64,
        nonce: [u8; NONCE_LEN],
    ) -> io::Result<Envelope> {
        if record_sequence == 0 || object_id == 0 || object_version == 0 {
            return Err(invalid_data("v3 envelope IDs and sequence must be nonzero"));
        }
        let mut envelope = [0u8; ENVELOPE_LEN];
        envelope[..4].copy_from_slice(&(CIPHERTEXT_LEN as u32).to_le_bytes());
        envelope[4] = record_type.page_type();
        envelope[8..16].copy_from_slice(&record_sequence.to_le_bytes());
        envelope[16..24].copy_from_slice(&object_id.to_le_bytes());
        envelope[24..32].copy_from_slice(&object_version.to_le_bytes());
        envelope[32..56].copy_from_slice(&nonce);
        Ok(envelope)
    }

    pub(crate) fn decode(
        envelope: &Envelope,
        expected_sequence: u64,
        offset: u64,
    ) -> io::Result<Self> {
        if u32::from_le_bytes([envelope[0], envelope[1], envelope[2], envelope[3]]) as usize
            != CIPHERTEXT_LEN
        {
            return Err(invalid_data("invalid v3 record ciphertext length"));
        }
        if envelope[5] != 0 || u16::from_le_bytes([envelope[6], envelope[7]]) != 0 {
            return Err(invalid_data("invalid v3 record flags or reserved bytes"));
        }
        let record_type = RecordType::from_byte(envelope[4])?;
        let record_sequence = u64::from_le_bytes(
            envelope[8..16]
                .try_into()
                .map_err(|_| invalid_data("invalid v3 record sequence"))?,
        );
        if record_sequence != expected_sequence
            || record_sequence
                != offset
                    .checked_sub(HEADER_LEN as u64)
                    .and_then(|delta| delta.checked_div(RECORD_LEN as u64))
                    .and_then(|ordinal| ordinal.checked_add(1))
                    .ok_or_else(|| invalid_data("invalid v3 record offset"))?
        {
            return Err(invalid_data("invalid v3 physical record sequence"));
        }
        let object_id = u64::from_le_bytes(
            envelope[16..24]
                .try_into()
                .map_err(|_| invalid_data("invalid v3 object ID"))?,
        );
        let object_version = u64::from_le_bytes(
            envelope[24..32]
                .try_into()
                .map_err(|_| invalid_data("invalid v3 object version"))?,
        );
        if object_id == 0 || object_version == 0 {
            return Err(invalid_data("v3 object IDs and versions must be nonzero"));
        }
        let nonce: [u8; NONCE_LEN] = envelope[32..56]
            .try_into()
            .map_err(|_| invalid_data("invalid v3 record nonce"))?;
        Ok(Self {
            record_type,
            record_sequence,
            object_id,
            object_version,
            nonce,
        })
    }
}

pub(crate) fn record_aad(header: &Header, envelope: &Envelope, offset: u64) -> Zeroizing<Vec<u8>> {
    let mut aad = Zeroizing::new(Vec::with_capacity(HEADER_LEN + ENVELOPE_LEN + 8));
    aad.extend_from_slice(header);
    aad.extend_from_slice(envelope);
    aad.extend_from_slice(&offset.to_le_bytes());
    aad
}

pub(crate) fn encrypt_record(
    key: &DataKey,
    header: &Header,
    envelope: &Envelope,
    offset: u64,
    plaintext: &PageImage,
) -> io::Result<Vec<u8>> {
    let nonce = envelope_nonce(envelope)?;
    let aad = record_aad(header, envelope, offset);
    let ciphertext = encrypt(key, &nonce, aad.as_slice(), plaintext)?;
    if ciphertext.len() != CIPHERTEXT_LEN {
        return Err(io::Error::other("unexpected v3 ciphertext length"));
    }
    let mut record = Vec::with_capacity(RECORD_LEN);
    record.extend_from_slice(envelope);
    record.extend_from_slice(&ciphertext);
    Ok(record)
}

pub(crate) fn decrypt_record(
    key: &DataKey,
    header: &Header,
    envelope: &Envelope,
    offset: u64,
    ciphertext: &[u8],
) -> io::Result<PageImage> {
    if ciphertext.len() != CIPHERTEXT_LEN {
        return Err(invalid_data("invalid v3 ciphertext length"));
    }
    let nonce = envelope_nonce(envelope)?;
    let aad = record_aad(header, envelope, offset);
    let plaintext = decrypt(key, &nonce, aad.as_slice(), ciphertext)?;
    plaintext
        .as_slice()
        .try_into()
        .map_err(|_| invalid_data("v3 decrypted page must be exactly 4096 bytes"))
}

fn envelope_nonce(envelope: &Envelope) -> io::Result<[u8; NONCE_LEN]> {
    envelope[32..56]
        .try_into()
        .map_err(|_| invalid_data("invalid v3 record nonce"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PageHeader {
    pub(crate) record_type: RecordType,
    pub(crate) object_id: u64,
    pub(crate) object_version: u64,
    pub(crate) commit_sequence: u64,
}

impl PageHeader {
    pub(crate) fn encode(
        record_type: RecordType,
        object_id: u64,
        object_version: u64,
        commit_sequence: u64,
    ) -> io::Result<[u8; 64]> {
        if object_id == 0 || object_version == 0 || commit_sequence == 0 {
            return Err(invalid_data(
                "v3 page IDs and commit sequence must be nonzero",
            ));
        }
        let mut header = [0u8; 64];
        header[..4].copy_from_slice(PAGE_MAGIC);
        header[4..6].copy_from_slice(&PAGE_VERSION.to_le_bytes());
        header[6] = record_type.page_type();
        header[8..16].copy_from_slice(&object_id.to_le_bytes());
        header[16..24].copy_from_slice(&object_version.to_le_bytes());
        header[24..32].copy_from_slice(&commit_sequence.to_le_bytes());
        Ok(header)
    }

    pub(crate) fn decode(image: &PageImage) -> io::Result<Self> {
        if &image[..4] != PAGE_MAGIC {
            return Err(invalid_data("invalid v3 page magic"));
        }
        if u16::from_le_bytes([image[4], image[5]]) != PAGE_VERSION {
            return Err(invalid_data("unsupported v3 page-image version"));
        }
        if image[7] != 0 {
            return Err(invalid_data("unknown v3 page flags"));
        }
        let record_type = RecordType::from_byte(image[6])?;
        let object_id = u64::from_le_bytes(
            image[8..16]
                .try_into()
                .map_err(|_| invalid_data("invalid v3 page object ID"))?,
        );
        let object_version = u64::from_le_bytes(
            image[16..24]
                .try_into()
                .map_err(|_| invalid_data("invalid v3 page object version"))?,
        );
        let commit_sequence = u64::from_le_bytes(
            image[24..32]
                .try_into()
                .map_err(|_| invalid_data("invalid v3 commit sequence"))?,
        );
        if object_id == 0 || object_version == 0 || commit_sequence == 0 {
            return Err(invalid_data(
                "v3 page IDs and commit sequence must be nonzero",
            ));
        }
        Ok(Self {
            record_type,
            object_id,
            object_version,
            commit_sequence,
        })
    }

    pub(crate) fn validate_identity(&self, envelope: &RecordEnvelope) -> io::Result<()> {
        if self.record_type != envelope.record_type
            || self.object_id != envelope.object_id
            || self.object_version != envelope.object_version
        {
            return Err(invalid_data("v3 envelope and page identity disagree"));
        }
        Ok(())
    }
}

pub(crate) fn make_empty_page(
    record_type: RecordType,
    object_id: u64,
    object_version: u64,
    commit_sequence: u64,
) -> io::Result<PageImage> {
    let header = PageHeader::encode(record_type, object_id, object_version, commit_sequence)?;
    let mut image = [0u8; PAGE_SIZE];
    image[..64].copy_from_slice(&header);
    match record_type {
        RecordType::Data => {
            image[32..34].copy_from_slice(&0u16.to_le_bytes());
            image[34..36].copy_from_slice(&64u16.to_le_bytes());
            image[36..38].copy_from_slice(&(PAGE_SIZE as u16).to_le_bytes());
        }
        RecordType::Catalog | RecordType::Commit => {
            image[32..64].fill(0);
        }
        RecordType::Overflow => return Err(invalid_data("overflow page requires a chunk")),
    }
    Ok(image)
}

pub(crate) fn validate_local_page(image: &PageImage) -> io::Result<PageHeader> {
    let header = PageHeader::decode(image)?;
    match header.record_type {
        RecordType::Data => validate_data_page(image)?,
        RecordType::Overflow => validate_overflow_page(image)?,
        RecordType::Catalog => validate_catalog_page(image)?,
        RecordType::Commit => validate_commit_page(image)?,
    }
    Ok(header)
}

fn validate_data_page(image: &PageImage) -> io::Result<()> {
    let slot_count = u16::from_le_bytes([image[32], image[33]]) as usize;
    let free_start = u16::from_le_bytes([image[34], image[35]]) as usize;
    let free_end = u16::from_le_bytes([image[36], image[37]]) as usize;
    if u16::from_le_bytes([image[38], image[39]]) != 0 || image[40..64].iter().any(|v| *v != 0) {
        return Err(invalid_data("invalid v3 data-page reserved fields"));
    }
    if slot_count > 310 {
        return Err(invalid_data("v3 data-page slot count exceeds limit"));
    }
    let expected_free_start = 64usize
        .checked_add(
            12usize
                .checked_mul(slot_count)
                .ok_or_else(|| invalid_data("v3 slot offset overflows"))?,
        )
        .ok_or_else(|| invalid_data("v3 slot offset overflows"))?;
    if free_start != expected_free_start || free_start > free_end || free_end > PAGE_SIZE {
        return Err(invalid_data("invalid v3 data-page free-space bounds"));
    }
    if slot_count == 0 {
        if free_start != 64 || free_end != PAGE_SIZE {
            return Err(invalid_data("invalid empty v3 data page"));
        }
        return Ok(());
    }

    let mut previous_id = 0u64;
    let mut payload_end = PAGE_SIZE;
    for index in 0..slot_count {
        let slot = 64usize
            .checked_add(
                index
                    .checked_mul(12)
                    .ok_or_else(|| invalid_data("v3 slot offset overflows"))?,
            )
            .ok_or_else(|| invalid_data("v3 slot offset overflows"))?;
        let record_id = u64::from_le_bytes(
            image[slot..slot + 8]
                .try_into()
                .map_err(|_| invalid_data("invalid v3 slot record ID"))?,
        );
        let offset = u16::from_le_bytes([image[slot + 8], image[slot + 9]]) as usize;
        let length = u16::from_le_bytes([image[slot + 10], image[slot + 11]]) as usize;
        if record_id == 0 || record_id <= previous_id {
            return Err(invalid_data("v3 record IDs must be nonzero and ordered"));
        }
        if length == 0 {
            return Err(invalid_data("v3 slot payload must be nonempty"));
        }
        let end = offset
            .checked_add(length)
            .ok_or_else(|| invalid_data("v3 payload range overflows"))?;
        if offset >= free_start && offset < PAGE_SIZE && end == payload_end {
            payload_end = offset;
        } else {
            return Err(invalid_data("v3 payload ranges are not tightly packed"));
        }
        previous_id = record_id;
    }
    if payload_end != free_end {
        return Err(invalid_data("v3 data-page free_end disagrees with payload"));
    }
    Ok(())
}

fn validate_overflow_page(image: &PageImage) -> io::Result<()> {
    if image[32..64].iter().skip(26).take(6).any(|v| *v != 0) {
        return Err(invalid_data("invalid v3 overflow reserved bytes"));
    }
    let owner = u64::from_le_bytes(
        image[32..40]
            .try_into()
            .map_err(|_| invalid_data("invalid v3 overflow owner"))?,
    );
    let chunk_index = u32::from_le_bytes([image[40], image[41], image[42], image[43]]);
    let chunk_count = u32::from_le_bytes([image[44], image[45], image[46], image[47]]);
    let next = u64::from_le_bytes(
        image[48..56]
            .try_into()
            .map_err(|_| invalid_data("invalid v3 overflow next page"))?,
    );
    let chunk_length = u16::from_le_bytes([image[56], image[57]]) as usize;
    if owner == 0 || chunk_count == 0 || chunk_index >= chunk_count {
        return Err(invalid_data("invalid v3 overflow identity or counters"));
    }
    if !(1..=OVERFLOW_CHUNK_SIZE).contains(&chunk_length) {
        return Err(invalid_data("invalid v3 overflow chunk length"));
    }
    if u64::from(chunk_index) + 1 == u64::from(chunk_count) {
        if next != 0 {
            return Err(invalid_data("v3 final overflow chunk has a next page"));
        }
    } else if next == 0 {
        return Err(invalid_data("v3 non-final overflow chunk has no next page"));
    }
    if image[64 + chunk_length..].iter().any(|v| *v != 0) {
        return Err(invalid_data("v3 overflow chunk padding must be zero"));
    }
    Ok(())
}

fn validate_catalog_page(image: &PageImage) -> io::Result<()> {
    let entry_count = u16::from_le_bytes([image[32], image[33]]) as usize;
    let lower_bound = u16::from_le_bytes([image[34], image[35]]) as usize;
    let upper_bound = u16::from_le_bytes([image[36], image[37]]) as usize;
    let level = u16::from_le_bytes([image[38], image[39]]) as usize;
    if entry_count > 126 {
        return Err(invalid_data("v3 catalog entry count exceeds limit"));
    }
    if level == 0 && entry_count == 0 {
        return Err(invalid_data("v3 catalog leaf must contain an entry"));
    }
    if lower_bound
        != 64usize
            .checked_add(
                32usize
                    .checked_mul(entry_count)
                    .ok_or_else(|| invalid_data("v3 catalog offset overflows"))?,
            )
            .ok_or_else(|| invalid_data("v3 catalog offset overflows"))?
        || upper_bound != PAGE_SIZE
    {
        return Err(invalid_data("invalid v3 catalog bounds"));
    }
    if level == 0 {
        let first_child_zero = image[40..64].iter().all(|v| *v == 0);
        if !first_child_zero {
            return Err(invalid_data("v3 leaf catalog page has child fields"));
        }
    } else if u64::from_le_bytes(
        image[40..48]
            .try_into()
            .map_err(|_| invalid_data("invalid catalog child offset"))?,
    ) == 0
        || u64::from_le_bytes(
            image[48..56]
                .try_into()
                .map_err(|_| invalid_data("invalid catalog child ID"))?,
        ) == 0
        || u64::from_le_bytes(
            image[56..64]
                .try_into()
                .map_err(|_| invalid_data("invalid catalog child version"))?,
        ) == 0
    {
        return Err(invalid_data(
            "v3 internal catalog child fields must be nonzero",
        ));
    }
    if image[lower_bound..upper_bound].iter().any(|v| *v != 0) {
        return Err(invalid_data("v3 catalog unused area must be zero"));
    }
    if level == 0 {
        let mut previous_page_id = 0u64;
        for index in 0..entry_count {
            let offset = 64usize
                .checked_add(
                    index
                        .checked_mul(32)
                        .ok_or_else(|| invalid_data("v3 catalog entry offset overflow"))?,
                )
                .ok_or_else(|| invalid_data("v3 catalog entry offset overflow"))?;
            let page_id = u64::from_le_bytes(
                image[offset..offset + 8]
                    .try_into()
                    .map_err(|_| invalid_data("invalid catalog page ID"))?,
            );
            let record_offset = u64::from_le_bytes(
                image[offset + 8..offset + 16]
                    .try_into()
                    .map_err(|_| invalid_data("invalid catalog record offset"))?,
            );
            let object_version = u64::from_le_bytes(
                image[offset + 16..offset + 24]
                    .try_into()
                    .map_err(|_| invalid_data("invalid catalog object version"))?,
            );
            let page_type = u16::from_le_bytes([image[offset + 24], image[offset + 25]]);
            if page_id == 0
                || (previous_page_id != 0 && page_id <= previous_page_id)
                || record_offset < HEADER_LEN as u64
                || (record_offset - HEADER_LEN as u64) % RECORD_LEN as u64 != 0
                || object_version == 0
                || !matches!(page_type, 1 | 2)
                || image[offset + 26..offset + 32].iter().any(|v| *v != 0)
            {
                return Err(invalid_data("invalid v3 catalog leaf entry"));
            }
            previous_page_id = page_id;
        }
    }
    Ok(())
}

fn validate_commit_page(image: &PageImage) -> io::Result<()> {
    if image[32..64].iter().any(|v| *v != 0) {
        return Err(invalid_data("v3 commit page type header must be zero"));
    }
    if image[152..PAGE_SIZE].iter().any(|v| *v != 0) {
        return Err(invalid_data("v3 commit reserved bytes must be zero"));
    }
    let commit_sequence = u64::from_le_bytes(
        image[64..72]
            .try_into()
            .map_err(|_| invalid_data("invalid v3 commit sequence"))?,
    );
    if commit_sequence == 0 {
        return Err(invalid_data("v3 commit sequence must be nonzero"));
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum V3Record {
    Inline {
        key: Vec<u8>,
        value: Vec<u8>,
    },
    Overflow {
        logical_body_length: u64,
        first_page_id: u64,
        chunk_count: u32,
    },
}

impl V3Record {
    pub(crate) fn encode_inline(key: &[u8], value: &[u8]) -> io::Result<Vec<u8>> {
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            return Err(invalid_input(
                "v3 key length is outside the supported range",
            ));
        }
        if value.len() > MAX_VALUE_LEN {
            return Err(invalid_input(
                "v3 value length is outside the supported range",
            ));
        }
        let key_len = u32::try_from(key.len())
            .map_err(|_| invalid_input("v3 key length is outside the supported range"))?;
        let value_len = u64::try_from(value.len())
            .map_err(|_| invalid_input("v3 value length is outside the supported range"))?;
        let mut bytes = Vec::with_capacity(
            16usize
                .saturating_add(key.len())
                .saturating_add(value.len()),
        );
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&0u8.to_le_bytes());
        bytes.push(0);
        bytes.extend_from_slice(&key_len.to_le_bytes());
        bytes.extend_from_slice(&value_len.to_le_bytes());
        bytes.extend_from_slice(key);
        bytes.extend_from_slice(value);
        if bytes.len() > INLINE_PAYLOAD_LIMIT {
            return Err(invalid_input(
                "v3 inline record exceeds its page payload limit",
            ));
        }
        Ok(bytes)
    }

    pub(crate) fn encode_overflow(
        logical_body_length: u64,
        first_page_id: u64,
        chunk_count: u32,
    ) -> io::Result<Vec<u8>> {
        if logical_body_length == 0
            || logical_body_length > MAX_LOGICAL_BODY_LEN as u64
            || first_page_id == 0
            || chunk_count == 0
            || chunk_count as usize > MAX_OVERFLOW_PAGES
        {
            return Err(invalid_input("invalid v3 overflow reference"));
        }
        let mut bytes = Vec::with_capacity(24);
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.push(1);
        bytes.push(0);
        bytes.extend_from_slice(&logical_body_length.to_le_bytes());
        bytes.extend_from_slice(&first_page_id.to_le_bytes());
        bytes.extend_from_slice(&chunk_count.to_le_bytes());
        Ok(bytes)
    }

    pub(crate) fn decode(payload: &[u8]) -> io::Result<Self> {
        if payload.len() < 4 {
            return Err(invalid_data("truncated v3 record payload"));
        }
        if u16::from_le_bytes([payload[0], payload[1]]) != 1 || payload[3] != 0 {
            return Err(invalid_data("invalid v3 record codec header"));
        }
        match payload[2] {
            0 => {
                if payload.len() < 16 {
                    return Err(invalid_data("truncated v3 inline record"));
                }
                let key_len =
                    u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
                let value_len = u64::from_le_bytes(
                    payload[8..16]
                        .try_into()
                        .map_err(|_| invalid_data("invalid v3 inline value length"))?,
                ) as usize;
                if key_len == 0 || key_len > MAX_KEY_LEN || value_len > MAX_VALUE_LEN {
                    return Err(invalid_data("invalid v3 inline key or value length"));
                }
                let end = key_len
                    .checked_add(value_len)
                    .and_then(|length| 16usize.checked_add(length))
                    .ok_or_else(|| invalid_data("v3 inline record length overflow"))?;
                if end != payload.len() {
                    return Err(invalid_data(
                        "v3 inline record length disagrees with payload",
                    ));
                }
                Ok(Self::Inline {
                    key: payload[16..16 + key_len].to_vec(),
                    value: payload[16 + key_len..].to_vec(),
                })
            }
            1 => {
                if payload.len() != 24 {
                    return Err(invalid_data("invalid v3 overflow reference length"));
                }
                let logical_body_length = u64::from_le_bytes(
                    payload[4..12]
                        .try_into()
                        .map_err(|_| invalid_data("invalid v3 overflow body length"))?,
                );
                let first_page_id = u64::from_le_bytes(
                    payload[12..20]
                        .try_into()
                        .map_err(|_| invalid_data("invalid v3 overflow page ID"))?,
                );
                let chunk_count =
                    u32::from_le_bytes([payload[20], payload[21], payload[22], payload[23]]);
                if logical_body_length == 0
                    || logical_body_length > MAX_LOGICAL_BODY_LEN as u64
                    || first_page_id == 0
                    || chunk_count == 0
                    || chunk_count as usize > MAX_OVERFLOW_PAGES
                {
                    return Err(invalid_data("invalid v3 overflow reference"));
                }
                Ok(Self::Overflow {
                    logical_body_length,
                    first_page_id,
                    chunk_count,
                })
            }
            _ => Err(invalid_data("unknown v3 record storage kind")),
        }
    }

    pub(crate) fn key(&self) -> Option<&[u8]> {
        match self {
            Self::Inline { key, .. } => Some(key),
            Self::Overflow { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CommitPayload {
    pub(crate) commit_sequence: u64,
    pub(crate) parent_commit_offset: u64,
    pub(crate) parent_commit_sequence: u64,
    pub(crate) catalog_root_offset: u64,
    pub(crate) catalog_root_object_id: u64,
    pub(crate) catalog_root_version: u64,
    pub(crate) next_record_id: u64,
    pub(crate) next_page_id: u64,
    pub(crate) next_catalog_object_id: u64,
    pub(crate) live_record_count: u64,
    pub(crate) live_page_count: u64,
}

impl CommitPayload {
    pub(crate) fn encode(&self) -> io::Result<PageImage> {
        if self.commit_sequence == 0
            || self.next_record_id == 0
            || self.next_page_id == 0
            || self.next_catalog_object_id == 0
        {
            return Err(invalid_data("v3 commit counters must be nonzero"));
        }
        self.validate_root_counts()?;
        let mut image = make_empty_commit_page(self.commit_sequence, self.commit_sequence)?;
        write_u64(&mut image, 64, self.commit_sequence);
        write_u64(&mut image, 72, self.parent_commit_offset);
        write_u64(&mut image, 80, self.parent_commit_sequence);
        write_u64(&mut image, 88, self.catalog_root_offset);
        write_u64(&mut image, 96, self.catalog_root_object_id);
        write_u64(&mut image, 104, self.catalog_root_version);
        write_u64(&mut image, 112, self.next_record_id);
        write_u64(&mut image, 120, self.next_page_id);
        write_u64(&mut image, 128, self.next_catalog_object_id);
        write_u64(&mut image, 136, self.live_record_count);
        write_u64(&mut image, 144, self.live_page_count);
        validate_local_page(&image)?;
        Ok(image)
    }

    pub(crate) fn decode(image: &PageImage) -> io::Result<Self> {
        let header = validate_local_page(image)?;
        if header.record_type != RecordType::Commit {
            return Err(invalid_data("v3 commit payload requires a commit page"));
        }
        let commit_sequence = read_u64(image, 64)?;
        if commit_sequence == 0 || commit_sequence != header.commit_sequence {
            return Err(invalid_data(
                "v3 commit sequence disagrees with page header",
            ));
        }
        if u64::from_le_bytes(
            image[8..16]
                .try_into()
                .map_err(|_| invalid_data("invalid commit object ID"))?,
        ) != commit_sequence
            || u64::from_le_bytes(
                image[16..24]
                    .try_into()
                    .map_err(|_| invalid_data("invalid commit object version"))?,
            ) != 1
        {
            return Err(invalid_data("v3 commit identity disagrees with sequence"));
        }
        let payload = Self {
            commit_sequence,
            parent_commit_offset: read_u64(image, 72)?,
            parent_commit_sequence: read_u64(image, 80)?,
            catalog_root_offset: read_u64(image, 88)?,
            catalog_root_object_id: read_u64(image, 96)?,
            catalog_root_version: read_u64(image, 104)?,
            next_record_id: read_u64(image, 112)?,
            next_page_id: read_u64(image, 120)?,
            next_catalog_object_id: read_u64(image, 128)?,
            live_record_count: read_u64(image, 136)?,
            live_page_count: read_u64(image, 144)?,
        };
        payload.validate_root_counts()?;
        Ok(payload)
    }

    pub(crate) fn validate_transitions(&self, parent: Option<&CommitPayload>) -> io::Result<()> {
        if self.next_record_id == 0 || self.next_page_id == 0 || self.next_catalog_object_id == 0 {
            return Err(invalid_data("v3 commit next-ID counters must be nonzero"));
        }
        if let Some(parent) = parent {
            if self.commit_sequence
                != parent
                    .commit_sequence
                    .checked_add(1)
                    .ok_or_else(|| invalid_data("v3 commit sequence overflow"))?
            {
                return Err(invalid_data("v3 commit sequence is not contiguous"));
            }
            if self.parent_commit_offset == 0
                || self.parent_commit_sequence != parent.commit_sequence
            {
                return Err(invalid_data("v3 commit parent link is invalid"));
            }
            if self.next_record_id < parent.next_record_id
                || self.next_page_id < parent.next_page_id
                || self.next_catalog_object_id < parent.next_catalog_object_id
            {
                return Err(invalid_data("v3 commit counters moved backward"));
            }
        } else {
            if self.commit_sequence != 1
                || self.parent_commit_offset != 0
                || self.parent_commit_sequence != 0
            {
                return Err(invalid_data("invalid first v3 commit"));
            }
        }
        self.validate_root_counts()?;
        Ok(())
    }

    fn validate_root_counts(&self) -> io::Result<()> {
        let root_is_empty = self.catalog_root_offset == 0
            && self.catalog_root_object_id == 0
            && self.catalog_root_version == 0;
        let root_is_present = self.catalog_root_offset != 0
            && self.catalog_root_object_id != 0
            && self.catalog_root_version != 0;
        if !root_is_empty && !root_is_present {
            return Err(invalid_data("v3 commit catalog root tuple is inconsistent"));
        }
        if root_is_empty {
            if self.live_record_count != 0 || self.live_page_count != 0 {
                return Err(invalid_data(
                    "v3 empty catalog root requires zero live counts",
                ));
            }
        } else if self.live_record_count == 0 || self.live_page_count == 0 {
            return Err(invalid_data(
                "v3 nonempty catalog root requires nonzero live counts",
            ));
        }
        Ok(())
    }
}

pub(crate) fn make_empty_commit_page(
    commit_sequence: u64,
    object_id: u64,
) -> io::Result<PageImage> {
    let mut image = make_empty_page(RecordType::Commit, object_id, 1, commit_sequence)?;
    image[64..152].fill(0);
    Ok(image)
}

pub(crate) fn make_data_page(
    page_id: u64,
    page_version: u64,
    commit_sequence: u64,
    records: &BTreeMap<u64, Vec<u8>>,
) -> io::Result<PageImage> {
    if page_id == 0 || page_version == 0 || commit_sequence == 0 {
        return Err(invalid_data(
            "v3 data-page IDs and commit sequence must be nonzero",
        ));
    }
    if records.len() > 310 {
        return Err(invalid_data("v3 data page has too many slots"));
    }
    let payload_size = records.values().try_fold(0usize, |total, payload| {
        if payload.is_empty() {
            return Err(invalid_data("v3 data-page payload must be nonempty"));
        }
        total
            .checked_add(payload.len())
            .ok_or_else(|| invalid_data("v3 data-page payload size overflow"))
    })?;
    let slot_count = records.len();
    let free_start = 64usize
        .checked_add(
            slot_count
                .checked_mul(12)
                .ok_or_else(|| invalid_data("v3 slot size overflow"))?,
        )
        .ok_or_else(|| invalid_data("v3 slot size overflow"))?;
    let free_end = PAGE_SIZE
        .checked_sub(payload_size)
        .ok_or_else(|| invalid_data("v3 data-page payload does not fit"))?;
    if free_start > free_end {
        return Err(invalid_data("v3 data-page does not fit"));
    }

    let mut image = make_empty_page(RecordType::Data, page_id, page_version, commit_sequence)?;
    image[32..34].copy_from_slice(
        &(u16::try_from(slot_count)
            .map_err(|_| invalid_data("v3 slot count exceeds u16"))?
            .to_le_bytes()),
    );
    image[34..36].copy_from_slice(
        &(u16::try_from(free_start)
            .map_err(|_| invalid_data("v3 free_start exceeds u16"))?
            .to_le_bytes()),
    );
    image[36..38].copy_from_slice(
        &(u16::try_from(free_end)
            .map_err(|_| invalid_data("v3 free_end exceeds u16"))?
            .to_le_bytes()),
    );
    image[38..64].fill(0);

    let mut payload_cursor = PAGE_SIZE;
    for (index, (record_id, payload)) in records.iter().enumerate() {
        if *record_id == 0 {
            return Err(invalid_data("v3 record ID must be nonzero"));
        }
        let slot = 64usize
            .checked_add(
                index
                    .checked_mul(12)
                    .ok_or_else(|| invalid_data("v3 slot offset overflow"))?,
            )
            .ok_or_else(|| invalid_data("v3 slot offset overflow"))?;
        payload_cursor = payload_cursor
            .checked_sub(payload.len())
            .ok_or_else(|| invalid_data("v3 payload size overflow"))?;
        let end = payload_cursor
            .checked_add(payload.len())
            .ok_or_else(|| invalid_data("v3 payload range overflow"))?;
        image[slot..slot + 8].copy_from_slice(&record_id.to_le_bytes());
        image[slot + 8..slot + 10].copy_from_slice(
            &(u16::try_from(payload_cursor)
                .map_err(|_| invalid_data("v3 payload offset exceeds u16"))?
                .to_le_bytes()),
        );
        image[slot + 10..slot + 12].copy_from_slice(
            &(u16::try_from(payload.len())
                .map_err(|_| invalid_data("v3 payload length exceeds u16"))?
                .to_le_bytes()),
        );
        image[payload_cursor..end].copy_from_slice(payload);
    }
    validate_local_page(&image)?;
    Ok(image)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_overflow_page(
    page_id: u64,
    page_version: u64,
    commit_sequence: u64,
    owner_record_id: u64,
    chunk_index: u32,
    chunk_count: u32,
    next_page_id: u64,
    chunk: &[u8],
) -> io::Result<PageImage> {
    if page_id == 0
        || page_version == 0
        || commit_sequence == 0
        || owner_record_id == 0
        || chunk_count == 0
        || chunk_index >= chunk_count
        || chunk.is_empty()
        || chunk.len() > OVERFLOW_CHUNK_SIZE
    {
        return Err(invalid_data("invalid v3 overflow page parameters"));
    }
    let final_chunk = u64::from(chunk_index) + 1 == u64::from(chunk_count);
    if final_chunk != (next_page_id == 0) {
        return Err(invalid_data("v3 overflow final/chaining link disagrees"));
    }

    let header = PageHeader::encode(RecordType::Overflow, page_id, page_version, commit_sequence)?;
    let mut image = [0u8; PAGE_SIZE];
    image[..64].copy_from_slice(&header);
    image[32..40].copy_from_slice(&owner_record_id.to_le_bytes());
    image[40..44].copy_from_slice(&chunk_index.to_le_bytes());
    image[44..48].copy_from_slice(&chunk_count.to_le_bytes());
    image[48..56].copy_from_slice(&next_page_id.to_le_bytes());
    image[56..58].copy_from_slice(
        &u16::try_from(chunk.len())
            .map_err(|_| invalid_data("v3 overflow chunk exceeds u16"))?
            .to_le_bytes(),
    );
    image[58..64].fill(0);
    image[64..64 + chunk.len()].copy_from_slice(chunk);
    image[64 + chunk.len()..].fill(0);
    validate_local_page(&image)?;
    Ok(image)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CatalogLeafEntry {
    pub(crate) page_id: u64,
    pub(crate) record_offset: u64,
    pub(crate) object_version: u64,
    pub(crate) page_type: u16,
}

pub(crate) fn make_catalog_leaf(
    object_id: u64,
    commit_sequence: u64,
    entries: &[CatalogLeafEntry],
) -> io::Result<PageImage> {
    if object_id == 0 || commit_sequence == 0 {
        return Err(invalid_data("v3 catalog identity must be nonzero"));
    }
    if entries.len() > MAX_CATALOG_ENTRIES {
        return Err(invalid_data("v3 catalog leaf entry count exceeds limit"));
    }
    for (index, entry) in entries.iter().enumerate() {
        if entry.page_id == 0
            || entry.record_offset == 0
            || entry.object_version == 0
            || !matches!(entry.page_type, 1 | 2)
        {
            return Err(invalid_data("invalid v3 catalog leaf entry"));
        }
        if index > 0 && entry.page_id <= entries[index - 1].page_id {
            return Err(invalid_data("v3 catalog page IDs must be ordered"));
        }
    }

    let header = PageHeader::encode(RecordType::Catalog, object_id, 1, commit_sequence)?;
    let mut image = [0u8; PAGE_SIZE];
    image[..64].copy_from_slice(&header);
    let entry_count = u16::try_from(entries.len())
        .map_err(|_| invalid_data("v3 catalog leaf entry count exceeds u16"))?;
    let lower_bound = u16::try_from(
        64usize
            .checked_add(
                32usize
                    .checked_mul(entries.len())
                    .ok_or_else(|| invalid_data("v3 catalog offset overflow"))?,
            )
            .ok_or_else(|| invalid_data("v3 catalog offset overflow"))?,
    )
    .map_err(|_| invalid_data("v3 catalog leaf exceeds page bounds"))?;
    image[32..34].copy_from_slice(&entry_count.to_le_bytes());
    image[34..36].copy_from_slice(&lower_bound.to_le_bytes());
    image[36..38].copy_from_slice(&(PAGE_SIZE as u16).to_le_bytes());
    image[38..40].copy_from_slice(&0u16.to_le_bytes());
    image[40..64].fill(0);

    for (index, entry) in entries.iter().enumerate() {
        let offset = 64usize
            .checked_add(
                index
                    .checked_mul(32)
                    .ok_or_else(|| invalid_data("v3 catalog offset overflow"))?,
            )
            .ok_or_else(|| invalid_data("v3 catalog offset overflow"))?;
        image[offset..offset + 8].copy_from_slice(&entry.page_id.to_le_bytes());
        image[offset + 8..offset + 16].copy_from_slice(&entry.record_offset.to_le_bytes());
        image[offset + 16..offset + 24].copy_from_slice(&entry.object_version.to_le_bytes());
        image[offset + 24..offset + 26].copy_from_slice(&entry.page_type.to_le_bytes());
        image[offset + 26..offset + 28].fill(0);
        image[offset + 28..offset + 32].fill(0);
    }
    validate_local_page(&image)?;
    Ok(image)
}

fn read_u64(image: &PageImage, offset: usize) -> io::Result<u64> {
    let end = offset
        .checked_add(8)
        .ok_or_else(|| invalid_data("v3 u64 field offset overflow"))?;
    let field = image
        .get(offset..end)
        .ok_or_else(|| invalid_data("v3 u64 field is outside the page"))?;
    let bytes: [u8; 8] = field
        .try_into()
        .map_err(|_| invalid_data("invalid v3 u64 field"))?;
    Ok(u64::from_le_bytes(bytes))
}

fn write_u64(image: &mut PageImage, offset: usize, value: u64) {
    image[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

pub(crate) fn validate_resource_limits(file_size: u64) -> io::Result<()> {
    if file_size < HEADER_LEN as u64 {
        return Err(invalid_data("v3 file is shorter than the container header"));
    }
    if file_size > MAX_V3_FILE_SIZE {
        return Err(invalid_data("v3 file exceeds the configured size limit"));
    }
    Ok(())
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
#[path = "v3_tests.rs"]
mod tests;
