use super::*;
use crate::crypto::random_nonce;

#[test]
fn v3_resource_constants_are_exact() {
    assert_eq!(MAX_COMPLETE_RECORD_COUNT, 4_220_774_002);
    assert_eq!(MAX_ALIGNED_V3_FILE_SIZE, 17_592_186_040_432);
    assert_eq!(MAX_TORN_SUFFIX, 3984);
    assert_eq!(MAX_V3_FILE_SIZE, 17_592_186_044_416);
}

#[test]
fn v3_header_round_trips_and_rejects_wrong_passphrase() {
    let (header, _) = make_header("correct horse battery staple").unwrap();
    assert!(validate_header(&header, "correct horse battery staple").is_ok());
    match validate_header(&header, "wrong passphrase") {
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::InvalidData),
        Ok(_) => panic!("wrong passphrase was accepted"),
    }
}

#[test]
fn v3_data_page_round_trip_and_corruption() {
    let mut image = make_empty_page(RecordType::Data, 1, 1, 1).unwrap();
    image[32..34].copy_from_slice(&1u16.to_le_bytes());
    image[34..36].copy_from_slice(&76u16.to_le_bytes());
    let bytes = b"abc";
    image[4093..4096].copy_from_slice(bytes);
    image[64..72].copy_from_slice(&1u64.to_le_bytes());
    image[72..74].copy_from_slice(&4093u16.to_le_bytes());
    image[74..76].copy_from_slice(&3u16.to_le_bytes());
    image[36..38].copy_from_slice(&4093u16.to_le_bytes());
    validate_local_page(&image).unwrap();

    image[4094] ^= 1;
    validate_local_page(&image).unwrap();

    let (header, key) = make_header("test passphrase").unwrap();
    let nonce = random_nonce().unwrap();
    let envelope = RecordEnvelope::encode(RecordType::Data, 1, 1, 1, nonce).unwrap();
    let record = encrypt_record(&key, &header, &envelope, HEADER_LEN as u64, &image).unwrap();
    let (plaintext_envelope, ciphertext) = record.split_at(ENVELOPE_LEN);
    let mut envelope_bytes = [0u8; ENVELOPE_LEN];
    envelope_bytes.copy_from_slice(plaintext_envelope);
    let decoded = decrypt_record(
        &key,
        &header,
        &envelope_bytes,
        HEADER_LEN as u64,
        ciphertext,
    )
    .unwrap();
    assert_eq!(decoded, image);
}

#[test]
fn v3_header_and_envelope_reject_invalid_values() {
    assert!(RecordEnvelope::encode(RecordType::Data, 0, 1, 1, [0u8; NONCE_LEN]).is_err());
    assert!(RecordEnvelope::encode(RecordType::Data, 1, 0, 1, [0u8; NONCE_LEN]).is_err());
    let header = [0u8; HEADER_LEN];
    match read_header(&header, "password") {
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::InvalidData),
        Ok(_) => panic!("invalid v3 header was accepted"),
    }
}

#[test]
fn v3_inline_and_overflow_record_codecs_round_trip() {
    let inline = V3Record::encode_inline(b"key", b"value").unwrap();
    match V3Record::decode(&inline).unwrap() {
        V3Record::Inline { key, value } => {
            assert_eq!(key, b"key");
            assert_eq!(value, b"value");
        }
        V3Record::Overflow { .. } => panic!("inline record decoded as overflow"),
    }

    let overflow = V3Record::encode_overflow(16_842_764, 42, 4178).unwrap();
    match V3Record::decode(&overflow).unwrap() {
        V3Record::Overflow {
            logical_body_length,
            first_page_id,
            chunk_count,
        } => {
            assert_eq!(logical_body_length, 16_842_764);
            assert_eq!(first_page_id, 42);
            assert_eq!(chunk_count, 4178);
        }
        V3Record::Inline { .. } => panic!("overflow record decoded as inline"),
    }

    assert!(V3Record::encode_inline(b"", b"value").is_err());
    assert!(V3Record::encode_overflow(0, 42, 1).is_err());
}

#[test]
fn v3_commit_payload_round_trip_and_contiguous_transitions() {
    let first = CommitPayload {
        commit_sequence: 1,
        parent_commit_offset: 0,
        parent_commit_sequence: 0,
        catalog_root_offset: 0,
        catalog_root_object_id: 0,
        catalog_root_version: 0,
        next_record_id: 1,
        next_page_id: 1,
        next_catalog_object_id: 1,
        live_record_count: 0,
        live_page_count: 0,
    };
    first.validate_transitions(None).unwrap();
    let first_image = first.encode().unwrap();
    assert_eq!(CommitPayload::decode(&first_image).unwrap(), first);

    let second = CommitPayload {
        commit_sequence: 2,
        parent_commit_offset: HEADER_LEN as u64,
        parent_commit_sequence: 1,
        catalog_root_offset: HEADER_LEN as u64 + RECORD_LEN as u64,
        catalog_root_object_id: 1,
        catalog_root_version: 1,
        next_record_id: 2,
        next_page_id: 2,
        next_catalog_object_id: 1,
        live_record_count: 1,
        live_page_count: 1,
    };
    second.validate_transitions(Some(&first)).unwrap();
}

#[test]
fn v3_commit_rejects_inconsistent_root_and_live_counts() {
    let mut commit = CommitPayload {
        commit_sequence: 1,
        parent_commit_offset: 0,
        parent_commit_sequence: 0,
        catalog_root_offset: 0,
        catalog_root_object_id: 0,
        catalog_root_version: 0,
        next_record_id: 1,
        next_page_id: 1,
        next_catalog_object_id: 1,
        live_record_count: 1,
        live_page_count: 1,
    };
    assert!(commit.validate_transitions(None).is_err());
    assert!(commit.encode().is_err());

    commit.catalog_root_offset = HEADER_LEN as u64;
    commit.catalog_root_object_id = 1;
    commit.catalog_root_version = 1;
    commit.live_record_count = 0;
    assert!(commit.validate_transitions(None).is_err());
    assert!(commit.encode().is_err());
}

#[test]
fn v3_data_page_codec_round_trip() {
    let mut records = BTreeMap::new();
    records.insert(1, V3Record::encode_inline(b"a", b"one").unwrap());
    records.insert(2, V3Record::encode_inline(b"b", b"two").unwrap());
    let page = make_data_page(1, 1, 1, &records).unwrap();
    let header = validate_local_page(&page).unwrap();
    assert_eq!(header.record_type, RecordType::Data);
    assert_eq!(header.object_id, 1);
    assert_eq!(header.object_version, 1);

    let mut damaged = page;
    damaged[39] ^= 1;
    assert!(validate_local_page(&damaged).is_err());
}

#[test]
fn v3_overflow_and_catalog_codecs_round_trip() {
    let overflow = make_overflow_page(7, 1, 1, 3, 0, 1, 0, b"overflow").unwrap();
    let header = validate_local_page(&overflow).unwrap();
    assert_eq!(header.record_type, RecordType::Overflow);
    assert_eq!(header.object_id, 7);

    let entries = [
        CatalogLeafEntry {
            page_id: 1,
            record_offset: 96,
            object_version: 1,
            page_type: 1,
        },
        CatalogLeafEntry {
            page_id: 7,
            record_offset: 4264,
            object_version: 1,
            page_type: 2,
        },
    ];
    let catalog = make_catalog_leaf(1, 1, &entries).unwrap();
    let catalog_header = validate_local_page(&catalog).unwrap();
    assert_eq!(catalog_header.record_type, RecordType::Catalog);
    assert_eq!(catalog_header.object_id, 1);

    let mut damaged = catalog;
    damaged[64] ^= 1;
    assert!(validate_local_page(&damaged).is_err());

    assert!(make_catalog_leaf(1, 1, &[]).is_err());
}

#[test]
fn v3_u64_reader_rejects_out_of_bounds_ranges() {
    let page = [0u8; PAGE_SIZE];
    assert!(read_u64(&page, PAGE_SIZE - 8).is_ok());
    assert!(read_u64(&page, PAGE_SIZE - 7).is_err());
    assert!(read_u64(&page, usize::MAX).is_err());
}
