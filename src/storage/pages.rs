use std::collections::BTreeMap;
use std::io;

use blake2::{Blake2s256, Digest};

pub(crate) const PAGE_SIZE: usize = 4096;
pub(crate) const HEADER_SIZE: usize = 64;
pub(crate) const SLOT_SIZE: usize = 12;
pub(crate) const MAX_RECORD_SIZE: usize = PAGE_SIZE - HEADER_SIZE - SLOT_SIZE;

const MAGIC: &[u8; 4] = b"RPGP";
const VERSION: u16 = 1;
const CHECKSUM_OFFSET: usize = 32;
const CHECKSUM_SIZE: usize = 32;
const CHECKSUM_DOMAIN: &[u8] = b"Re-load page image v1";

type PageImage = [u8; PAGE_SIZE];

#[derive(Clone)]
pub(crate) struct Page {
    image: PageImage,
}

impl Page {
    pub(crate) fn new(page_id: u64, generation: u64) -> io::Result<Self> {
        if page_id == 0 || generation == 0 {
            return Err(invalid_data("page ID and generation must be nonzero"));
        }

        let mut image = [0; PAGE_SIZE];
        image[..4].copy_from_slice(MAGIC);
        image[4..6].copy_from_slice(&VERSION.to_le_bytes());
        image[8..16].copy_from_slice(&page_id.to_le_bytes());
        image[16..24].copy_from_slice(&generation.to_le_bytes());
        image[26..28].copy_from_slice(&(HEADER_SIZE as u16).to_le_bytes());
        image[28..30].copy_from_slice(&(PAGE_SIZE as u16).to_le_bytes());
        seal(&mut image);
        Ok(Self { image })
    }

    pub(crate) fn parse(image: &[u8]) -> io::Result<Self> {
        let image: PageImage = image
            .try_into()
            .map_err(|_| invalid_data("page image must be exactly 4096 bytes"))?;
        validate_image(&image)?;
        Ok(Self { image })
    }

    pub(crate) fn as_bytes(&self) -> &[u8; PAGE_SIZE] {
        &self.image
    }

    pub(crate) fn page_id(&self) -> u64 {
        read_u64(&self.image, 8)
    }

    pub(crate) fn generation(&self) -> u64 {
        read_u64(&self.image, 16)
    }

    pub(crate) fn verify(&self) -> io::Result<()> {
        validate_image(&self.image)
    }

    pub(crate) fn records(&self) -> io::Result<BTreeMap<u64, Vec<u8>>> {
        self.verify()?;
        let count = read_u16(&self.image, 24) as usize;
        let mut records = BTreeMap::new();
        for index in 0..count {
            let slot_start = slot_offset(index)?;
            let record_id = read_u64(&self.image, slot_start);
            let offset = read_u16(&self.image, slot_start + 8) as usize;
            let length = read_u16(&self.image, slot_start + 10) as usize;
            let end = offset
                .checked_add(length)
                .ok_or_else(|| invalid_data("record range overflows"))?;
            records.insert(record_id, self.image[offset..end].to_vec());
        }
        Ok(records)
    }

    pub(crate) fn record(&self, record_id: u64) -> io::Result<Option<&[u8]>> {
        self.verify()?;
        let count = read_u16(&self.image, 24) as usize;
        for index in 0..count {
            let slot_start = slot_offset(index)?;
            let current_id = read_u64(&self.image, slot_start);
            if current_id == record_id {
                let offset = read_u16(&self.image, slot_start + 8) as usize;
                let length = read_u16(&self.image, slot_start + 10) as usize;
                let end = offset
                    .checked_add(length)
                    .ok_or_else(|| invalid_data("record range overflows"))?;
                return Ok(Some(&self.image[offset..end]));
            }
            if current_id > record_id {
                break;
            }
        }
        Ok(None)
    }

    pub(crate) fn with_records(
        page_id: u64,
        generation: u64,
        records: &BTreeMap<u64, Vec<u8>>,
    ) -> io::Result<Self> {
        if page_id == 0 || generation == 0 {
            return Err(invalid_data("page ID and generation must be nonzero"));
        }
        let count = u16::try_from(records.len())
            .map_err(|_| invalid_data("page slot count exceeds its field"))?;
        let free_start = HEADER_SIZE
            .checked_add(
                SLOT_SIZE
                    .checked_mul(records.len())
                    .ok_or_else(|| invalid_data("slot directory size overflows"))?,
            )
            .ok_or_else(|| invalid_data("slot directory size overflows"))?;
        let payload_size = records.values().try_fold(0usize, |sum, bytes| {
            validate_record(bytes)?;
            sum.checked_add(bytes.len())
                .ok_or_else(|| invalid_data("page payload size overflows"))
        })?;
        let free_end = PAGE_SIZE
            .checked_sub(payload_size)
            .ok_or_else(|| invalid_data("records do not fit in page"))?;
        if free_start > free_end {
            return Err(invalid_data("records do not fit in page"));
        }

        let mut image = [0; PAGE_SIZE];
        image[..4].copy_from_slice(MAGIC);
        image[4..6].copy_from_slice(&VERSION.to_le_bytes());
        image[8..16].copy_from_slice(&page_id.to_le_bytes());
        image[16..24].copy_from_slice(&generation.to_le_bytes());
        image[24..26].copy_from_slice(&count.to_le_bytes());
        image[26..28].copy_from_slice(
            &u16::try_from(free_start)
                .map_err(|_| invalid_data("slot directory exceeds page bounds"))?
                .to_le_bytes(),
        );
        image[28..30].copy_from_slice(
            &u16::try_from(free_end)
                .map_err(|_| invalid_data("payload offset exceeds page bounds"))?
                .to_le_bytes(),
        );

        let mut payload_cursor = PAGE_SIZE;
        for (index, (&record_id, bytes)) in records.iter().enumerate() {
            if record_id == 0 {
                return Err(invalid_data("record ID must be nonzero"));
            }
            let slot = slot_offset(index)?;
            payload_cursor = payload_cursor
                .checked_sub(bytes.len())
                .ok_or_else(|| invalid_data("records do not fit in page"))?;
            let payload_end = payload_cursor
                .checked_add(bytes.len())
                .ok_or_else(|| invalid_data("record range overflows"))?;
            if payload_cursor < free_start || payload_end > PAGE_SIZE {
                return Err(invalid_data("records do not fit in page"));
            }
            image[slot..slot + 8].copy_from_slice(&record_id.to_le_bytes());
            image[slot + 8..slot + 10].copy_from_slice(
                &u16::try_from(payload_cursor)
                    .map_err(|_| invalid_data("record offset exceeds page bounds"))?
                    .to_le_bytes(),
            );
            image[slot + 10..slot + 12].copy_from_slice(
                &u16::try_from(bytes.len())
                    .map_err(|_| invalid_data("record length exceeds page bounds"))?
                    .to_le_bytes(),
            );
            image[payload_cursor..payload_end].copy_from_slice(bytes);
        }

        seal(&mut image);
        validate_image(&image)?;
        Ok(Self { image })
    }
}

fn validate_image(image: &PageImage) -> io::Result<()> {
    if &image[..4] != MAGIC {
        return Err(invalid_data("invalid page image magic"));
    }
    if read_u16(image, 4) != VERSION {
        return Err(invalid_data("unsupported page image version"));
    }
    if read_u16(image, 6) != 0 {
        return Err(invalid_data("unknown page image flags"));
    }
    if read_u64(image, 8) == 0 || read_u64(image, 16) == 0 {
        return Err(invalid_data("page ID and generation must be nonzero"));
    }
    if read_u16(image, 30) != 0 {
        return Err(invalid_data("page reserved field must be zero"));
    }
    if !checksum_matches(image) {
        return Err(invalid_data("page checksum mismatch"));
    }

    let count = read_u16(image, 24) as usize;
    let free_start = HEADER_SIZE
        .checked_add(
            SLOT_SIZE
                .checked_mul(count)
                .ok_or_else(|| invalid_data("slot directory size overflows"))?,
        )
        .ok_or_else(|| invalid_data("slot directory size overflows"))?;
    let stored_free_start = read_u16(image, 26) as usize;
    let free_end = read_u16(image, 28) as usize;
    if free_start != stored_free_start || free_start > free_end || free_end > PAGE_SIZE {
        return Err(invalid_data("invalid page free-space bounds"));
    }
    if count == 0 {
        if free_end != PAGE_SIZE {
            return Err(invalid_data("empty page must have free_end at page end"));
        }
        return Ok(());
    }
    if free_start >= PAGE_SIZE {
        return Err(invalid_data("slot directory leaves no payload space"));
    }

    let mut previous_id = 0u64;
    let mut expected_payload_end = PAGE_SIZE;
    for index in 0..count {
        let slot = slot_offset(index)?;
        let record_id = read_u64(image, slot);
        let offset = read_u16(image, slot + 8) as usize;
        let length = read_u16(image, slot + 10) as usize;
        if record_id == 0 || record_id <= previous_id {
            return Err(invalid_data(
                "record IDs must be nonzero and strictly ordered",
            ));
        }
        if length == 0 {
            return Err(invalid_data("page records must not be empty"));
        }
        let end = offset
            .checked_add(length)
            .ok_or_else(|| invalid_data("record range overflows"))?;
        let expected_offset = expected_payload_end
            .checked_sub(length)
            .ok_or_else(|| invalid_data("record payload exceeds page bounds"))?;
        if offset != expected_offset || end != expected_payload_end || offset < free_start {
            return Err(invalid_data("record payload ranges are not tightly packed"));
        }
        expected_payload_end = offset;
        previous_id = record_id;
    }
    if expected_payload_end != free_end {
        return Err(invalid_data("page free_end does not match packed payload"));
    }
    Ok(())
}

fn validate_record(record: &[u8]) -> io::Result<()> {
    if record.is_empty() || record.len() > MAX_RECORD_SIZE {
        return Err(invalid_input(
            "record length is outside the supported range",
        ));
    }
    Ok(())
}

fn slot_offset(index: usize) -> io::Result<usize> {
    SLOT_SIZE
        .checked_mul(index)
        .and_then(|offset| HEADER_SIZE.checked_add(offset))
        .ok_or_else(|| invalid_data("slot offset overflows"))
}

fn read_u16(image: &[u8; PAGE_SIZE], offset: usize) -> u16 {
    u16::from_le_bytes([image[offset], image[offset + 1]])
}

fn read_u64(image: &[u8; PAGE_SIZE], offset: usize) -> u64 {
    u64::from_le_bytes([
        image[offset],
        image[offset + 1],
        image[offset + 2],
        image[offset + 3],
        image[offset + 4],
        image[offset + 5],
        image[offset + 6],
        image[offset + 7],
    ])
}

fn seal(image: &mut PageImage) {
    image[CHECKSUM_OFFSET..CHECKSUM_OFFSET + CHECKSUM_SIZE].fill(0);
    let checksum = checksum(image);
    image[CHECKSUM_OFFSET..CHECKSUM_OFFSET + CHECKSUM_SIZE].copy_from_slice(&checksum);
}

fn checksum_matches(image: &PageImage) -> bool {
    let stored = &image[CHECKSUM_OFFSET..CHECKSUM_OFFSET + CHECKSUM_SIZE];
    let mut zeroed = *image;
    zeroed[CHECKSUM_OFFSET..CHECKSUM_OFFSET + CHECKSUM_SIZE].fill(0);
    stored == checksum(&zeroed)
}

fn checksum(image: &PageImage) -> [u8; CHECKSUM_SIZE] {
    let mut hasher = Blake2s256::new();
    hasher.update(CHECKSUM_DOMAIN);
    hasher.update(image);
    hasher.finalize().into()
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
