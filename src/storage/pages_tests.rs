use std::collections::BTreeMap;
use std::io;

use blake2::{Blake2s256, Digest};

use super::Page;

const PAGE_SIZE: usize = 4096;
const HEADER_SIZE: usize = 64;
const SLOT_SIZE: usize = 12;

fn checksum(image: &mut [u8]) {
    image[32..64].fill(0);
    let mut hasher = Blake2s256::new();
    hasher.update(b"Re-load page image v1");
    hasher.update(&*image);
    let digest = hasher.finalize();
    image[32..64].copy_from_slice(&digest);
}

fn empty_page(page_id: u64, generation: u64) -> [u8; PAGE_SIZE] {
    let mut image = [0u8; PAGE_SIZE];
    image[0..4].copy_from_slice(b"RPGP");
    image[4..6].copy_from_slice(&1u16.to_le_bytes());
    image[8..16].copy_from_slice(&page_id.to_le_bytes());
    image[16..24].copy_from_slice(&generation.to_le_bytes());
    image[24..26].copy_from_slice(&0u16.to_le_bytes());
    image[26..28].copy_from_slice(&64u16.to_le_bytes());
    image[28..30].copy_from_slice(&4096u16.to_le_bytes());
    checksum(&mut image);
    image
}

fn packed_page(page_id: u64, generation: u64, records: &[(u64, &[u8])]) -> [u8; PAGE_SIZE] {
    let mut image = [0u8; PAGE_SIZE];
    image[0..4].copy_from_slice(b"RPGP");
    image[4..6].copy_from_slice(&1u16.to_le_bytes());
    image[8..16].copy_from_slice(&page_id.to_le_bytes());
    image[16..24].copy_from_slice(&generation.to_le_bytes());
    let count = u16::try_from(records.len()).unwrap();
    image[24..26].copy_from_slice(&count.to_le_bytes());
    let free_start = HEADER_SIZE + SLOT_SIZE * records.len();
    image[26..28].copy_from_slice(&(free_start as u16).to_le_bytes());

    let mut payload_end = PAGE_SIZE;
    for (index, (id, bytes)) in records.iter().enumerate() {
        let offset = payload_end - bytes.len();
        let slot = HEADER_SIZE + index * SLOT_SIZE;
        image[slot..slot + 8].copy_from_slice(&id.to_le_bytes());
        image[slot + 8..slot + 10].copy_from_slice(&(offset as u16).to_le_bytes());
        image[slot + 10..slot + 12].copy_from_slice(&(bytes.len() as u16).to_le_bytes());
        image[offset..payload_end].copy_from_slice(bytes);
        payload_end = offset;
    }
    image[28..30].copy_from_slice(&(payload_end as u16).to_le_bytes());
    checksum(&mut image);
    image
}

fn assert_invalid_data(image: &[u8]) {
    match Page::parse(image) {
        Ok(_) => panic!("malformed page image was accepted"),
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::InvalidData),
    }
}

#[test]
fn encodes_exact_header_fields_for_empty_and_packed_images() {
    let empty = empty_page(7, 3);
    assert_eq!(&empty[..4], b"RPGP");
    assert_eq!(u16::from_le_bytes(empty[4..6].try_into().unwrap()), 1);
    assert_eq!(u16::from_le_bytes(empty[6..8].try_into().unwrap()), 0);
    assert_eq!(u64::from_le_bytes(empty[8..16].try_into().unwrap()), 7);
    assert_eq!(u64::from_le_bytes(empty[16..24].try_into().unwrap()), 3);
    assert_eq!(u16::from_le_bytes(empty[24..26].try_into().unwrap()), 0);
    assert_eq!(u16::from_le_bytes(empty[26..28].try_into().unwrap()), 64);
    assert_eq!(u16::from_le_bytes(empty[28..30].try_into().unwrap()), 4096);
    assert_eq!(u16::from_le_bytes(empty[30..32].try_into().unwrap()), 0);
    Page::parse(&empty).unwrap();

    let records = [(1, &b"one"[..]), (2, &b"two-two"[..])];
    let packed = packed_page(8, 4, &records);
    assert_eq!(packed.len(), 4096);
    assert_eq!(u16::from_le_bytes(packed[24..26].try_into().unwrap()), 2);
    assert_eq!(u16::from_le_bytes(packed[26..28].try_into().unwrap()), 88);
    assert_eq!(u16::from_le_bytes(packed[28..30].try_into().unwrap()), 4086);
    Page::parse(&packed).unwrap();
}

#[test]
fn blake2s_known_answer_vector_matches_independent_implementation() {
    let page = Page::new(1, 1).unwrap();
    // Independently computed with Node.js crypto.createHash("blake2s256")
    // over the domain bytes followed by the page image with checksum bytes zeroed.
    assert_eq!(
        &page.as_bytes()[32..64],
        &[
            0x66, 0x3b, 0x5d, 0x04, 0x07, 0x46, 0x89, 0x04, 0xd5, 0x1c, 0xf3, 0x8c, 0xff, 0xb5,
            0x8b, 0x67, 0x8a, 0xac, 0xe6, 0xc5, 0x64, 0xf9, 0x92, 0x70, 0x0e, 0x63, 0x2a, 0x7c,
            0x08, 0x96, 0x1d, 0x4f,
        ]
    );
}

#[test]
fn exactly_310_one_byte_slots_fit_and_311_do_not() {
    let mut records = BTreeMap::new();
    for id in 1..=310u64 {
        records.insert(id, vec![0x51]);
    }
    assert_eq!(records.len(), 310);
    assert!(Page::with_records(1, 1, &records).is_ok());

    records.insert(311, vec![0x52]);
    assert_eq!(records.len(), 311);
    match Page::with_records(1, 1, &records) {
        Ok(_) => panic!("311 one-byte slots unexpectedly fit"),
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::InvalidData),
    }
}

#[test]
fn rejects_wrong_image_size_magic_version_flags_reserved_and_zero_ids() {
    assert_invalid_data(&[0u8; PAGE_SIZE - 1]);

    for offset in [0usize, 4, 6, 30] {
        let mut image = empty_page(1, 1);
        match offset {
            0 => image[0] ^= 0xff,
            4 => image[5] = 2,
            6 => image[6] = 1,
            30 => image[30] = 1,
            _ => unreachable!(),
        }
        assert_invalid_data(&image);
    }
    let mut no_page_id = empty_page(1, 1);
    no_page_id[8..16].fill(0);
    assert_invalid_data(&no_page_id);
    let mut no_generation = empty_page(1, 1);
    no_generation[16..24].fill(0);
    assert_invalid_data(&no_generation);
}

#[test]
fn rejects_checksum_corruption() {
    let mut image = empty_page(10, 2);
    image[4095] ^= 1;
    assert_invalid_data(&image);
}

#[test]
fn rejects_free_bounds_slot_bounds_empty_and_payload_bounds() {
    let mut bad_free_start = empty_page(1, 1);
    bad_free_start[26..28].copy_from_slice(&76u16.to_le_bytes());
    checksum(&mut bad_free_start);
    assert_invalid_data(&bad_free_start);

    let mut bad_free_end = empty_page(1, 1);
    bad_free_end[28..30].copy_from_slice(&4097u16.to_le_bytes());
    checksum(&mut bad_free_end);
    assert_invalid_data(&bad_free_end);

    let mut overlap = packed_page(1, 1, &[(1, b"abc"), (2, b"def")]);
    let first_slot = HEADER_SIZE;
    overlap[first_slot + 8..first_slot + 10].copy_from_slice(&4085u16.to_le_bytes());
    checksum(&mut overlap);
    assert_invalid_data(&overlap);

    let mut gap = packed_page(1, 1, &[(1, b"abc")]);
    gap[28..30].copy_from_slice(&4090u16.to_le_bytes());
    checksum(&mut gap);
    assert_invalid_data(&gap);
}

#[test]
fn rejects_empty_duplicate_or_zero_record_ids_and_unordered_slots() {
    let mut duplicate = packed_page(1, 1, &[(1, b"aaa"), (1, b"bbb")]);
    checksum(&mut duplicate);
    assert_invalid_data(&duplicate);

    let mut zero = packed_page(1, 1, &[(0, b"aaa")]);
    checksum(&mut zero);
    assert_invalid_data(&zero);

    let mut unordered = packed_page(1, 1, &[(2, b"aaa"), (1, b"bbb")]);
    checksum(&mut unordered);
    assert_invalid_data(&unordered);
}

#[test]
fn rejects_slot_offset_outside_the_packed_region() {
    let mut overflow = packed_page(1, 1, &[(1, b"abc")]);
    overflow[72..74].copy_from_slice(&65535u16.to_le_bytes());
    checksum(&mut overflow);
    assert_invalid_data(&overflow);
}

#[test]
fn rejects_overlapping_slot_ranges() {
    let mut overlap = packed_page(1, 1, &[(1, b"aaa"), (2, b"bbb")]);
    overlap[72..74].copy_from_slice(&4090u16.to_le_bytes());
    checksum(&mut overlap);
    assert_invalid_data(&overlap);
}

#[test]
fn rejects_zero_slot_length() {
    let mut zero_length = packed_page(1, 1, &[(1, b"abc")]);
    zero_length[74..76].copy_from_slice(&0u16.to_le_bytes());
    checksum(&mut zero_length);
    assert_invalid_data(&zero_length);
}
