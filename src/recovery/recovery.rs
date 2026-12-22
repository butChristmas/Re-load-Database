use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use crate::crypto::{DataKey, NONCE_LEN, TAG_LEN};
use crate::index::IndexManager;
use crate::storage::format::{self, Header, HEADER_LEN, MAX_CIPHERTEXT_LEN};
use crate::transaction::ResourcePolicy;

use super::consistency::validate_sequence;

pub(crate) fn recover(
    file: &mut File,
    header: &Header,
    key: &DataKey,
    policy: ResourcePolicy,
) -> io::Result<(IndexManager, u64)> {
    scan_frames(file, header, key, true, policy)
}

pub(crate) fn verify_with_policy(
    file: &mut File,
    header: &Header,
    key: &DataKey,
    policy: ResourcePolicy,
) -> io::Result<(IndexManager, u64)> {
    scan_frames(file, header, key, false, policy)
}

fn scan_frames(
    file: &mut File,
    header: &Header,
    key: &DataKey,
    repair_torn_tail: bool,
    policy: ResourcePolicy,
) -> io::Result<(IndexManager, u64)> {
    scan_frames_from(file, header, key, repair_torn_tail, 1, policy)
}

fn scan_frames_from(
    file: &mut File,
    header: &Header,
    key: &DataKey,
    repair_torn_tail: bool,
    starting_sequence: u64,
    policy: ResourcePolicy,
) -> io::Result<(IndexManager, u64)> {
    let file_len = file.metadata()?.len();
    policy.check_file_len(file_len)?;
    let mut offset = HEADER_LEN as u64;
    let mut last_valid_offset = offset;
    let mut expected_sequence = starting_sequence;
    let mut records = IndexManager::new();

    while offset < file_len {
        let remaining = file_len - offset;
        if remaining == 0 {
            break;
        }
        if remaining < 4 {
            handle_torn_tail(file, last_valid_offset, repair_torn_tail)?;
            if repair_torn_tail {
                break;
            }
        }

        file.seek(SeekFrom::Start(offset))?;
        let mut length_bytes = [0; 4];
        file.read_exact(&mut length_bytes)?;
        let ciphertext_len = u32::from_le_bytes(length_bytes) as usize;
        if !(TAG_LEN..=MAX_CIPHERTEXT_LEN).contains(&ciphertext_len) {
            return Err(invalid_data("invalid encrypted transaction frame length"));
        }

        let total_len = 4 + NONCE_LEN as u64 + ciphertext_len as u64;
        if total_len > remaining {
            handle_torn_tail(file, last_valid_offset, repair_torn_tail)?;
            if repair_torn_tail {
                break;
            }
        }

        let (live_count, live_payload) = records.stats();
        let live_charge = policy.check_live(live_count, live_payload)?;
        policy.check_frame_allocation(live_charge, ciphertext_len)?;

        fn handle_torn_tail(file: &mut File, valid_len: u64, repair: bool) -> io::Result<()> {
            if repair {
                truncate_torn_tail(file, valid_len)
            } else {
                Err(invalid_data("incomplete final transaction frame"))
            }
        }

        let mut nonce = [0; NONCE_LEN];
        file.read_exact(&mut nonce)?;
        let mut ciphertext = vec![0; ciphertext_len];
        file.read_exact(&mut ciphertext)?;
        let (sequence, operations) =
            format::decode_frame(&length_bytes, &nonce, &ciphertext, key, header)?;
        validate_sequence(sequence, expected_sequence)?;
        let operation_count = operations.len();
        let mut operation_bytes = 0usize;
        for operation in &operations {
            let (key, value_len) = match operation {
                crate::storage::Operation::Put { key, value } => (key.len(), Some(value.len())),
                crate::storage::Operation::Delete { key } => (key.len(), None),
            };
            operation_bytes = operation_bytes
                .checked_add(key)
                .and_then(|n| n.checked_add(value_len.unwrap_or(0)))
                .ok_or_else(|| invalid_data("v2 recovery charge overflow"))?;
        }
        let prepared = records
            .prepare(operations)
            .ok_or_else(|| invalid_data("v2 live-state accounting overflow"))?;
        let (new_count, new_payload) = prepared.stats();
        policy.check_recovery_transition(
            live_charge,
            ciphertext_len,
            operation_bytes,
            operation_count,
            new_count,
            new_payload,
        )?;
        records.stage(&prepared);
        records.publish(prepared);
        offset += total_len;
        last_valid_offset = offset;
        if sequence == u64::MAX {
            if offset != file_len {
                return Err(invalid_data("transaction frame follows terminal sequence"));
            }
            return Ok((records, sequence));
        }
        expected_sequence = expected_sequence
            .checked_add(1)
            .ok_or_else(|| invalid_data("transaction sequence overflow"))?;
    }

    Ok((records, expected_sequence - 1))
}

fn truncate_torn_tail(file: &mut File, valid_len: u64) -> io::Result<()> {
    file.set_len(valid_len)?;
    file.sync_all()
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{scan_frames_from, verify_with_policy};
    use crate::backup::restore_encrypted_backup;
    use crate::storage::format;
    use crate::storage::Operation;
    use crate::transaction::ResourcePolicy;

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

    fn test_path(label: &str) -> PathBuf {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "re-load-database-recovery-{label}-{}-{id}.db",
            std::process::id()
        ))
    }

    #[test]
    fn accepts_terminal_max_sequence_and_rejects_a_following_frame() {
        let password = "correct horse battery staple";
        let (header, key) = format::make_header(password).unwrap();

        let terminal_path = test_path("terminal");
        let terminal_frame = format::encode_frame(
            u64::MAX,
            &[Operation::Put {
                key: b"terminal".to_vec(),
                value: b"value".to_vec(),
            }],
            &key,
            &header,
        )
        .unwrap();
        let mut terminal_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&terminal_path)
            .unwrap();
        terminal_file.write_all(&header).unwrap();
        terminal_file.write_all(&terminal_frame).unwrap();
        terminal_file.sync_all().unwrap();
        let (_records, sequence) = scan_frames_from(
            &mut terminal_file,
            &header,
            &key,
            false,
            u64::MAX,
            ResourcePolicy::DEFAULT,
        )
        .unwrap();
        assert_eq!(sequence, u64::MAX);
        drop(terminal_file);
        fs::remove_file(&terminal_path).unwrap();

        let following_path = test_path("after-terminal");
        let following_frame = format::encode_frame(
            1,
            &[Operation::Put {
                key: b"late".to_vec(),
                value: b"frame".to_vec(),
            }],
            &key,
            &header,
        )
        .unwrap();
        let mut following_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&following_path)
            .unwrap();
        following_file.write_all(&header).unwrap();
        following_file.write_all(&terminal_frame).unwrap();
        following_file.write_all(&following_frame).unwrap();
        following_file.sync_all().unwrap();
        let error = match scan_frames_from(
            &mut following_file,
            &header,
            &key,
            false,
            u64::MAX,
            ResourcePolicy::DEFAULT,
        ) {
            Ok(_) => panic!("frame after terminal sequence was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        drop(following_file);
        fs::remove_file(&following_path).unwrap();
    }

    #[test]
    fn torn_restore_rejects_and_preserves_source() {
        let password = "correct horse battery staple";
        let source = test_path("torn-source");
        let destination = test_path("torn-destination");
        let (header, key) = format::make_header(password).unwrap();
        let frame = format::encode_frame(
            1,
            &[Operation::Put {
                key: b"durable".to_vec(),
                value: b"value".to_vec(),
            }],
            &key,
            &header,
        )
        .unwrap();
        let mut bytes = header.to_vec();
        bytes.extend_from_slice(&frame);
        bytes.extend_from_slice(&[0x10, 0x00, 0x00, 0x00, 0x01, 0x02]);
        fs::write(&source, &bytes).unwrap();

        let error = restore_encrypted_backup(&source, &destination, password).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert!(!destination.exists());

        fs::remove_file(source).unwrap();
    }

    #[test]
    fn verify_does_not_repair_torn_tail() {
        let password = "correct horse battery staple";
        let path = test_path("verify-torn");
        let (header, key) = format::make_header(password).unwrap();
        let frame = format::encode_frame(
            1,
            &[Operation::Put {
                key: b"durable".to_vec(),
                value: b"value".to_vec(),
            }],
            &key,
            &header,
        )
        .unwrap();
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.write_all(&header).unwrap();
        file.write_all(&frame).unwrap();
        file.write_all(&[0x10, 0x00, 0x00, 0x00, 0x01, 0x02])
            .unwrap();
        file.sync_all().unwrap();
        let original_len = file.metadata().unwrap().len();

        let error = match verify_with_policy(&mut file, &header, &key, ResourcePolicy::DEFAULT) {
            Ok(_) => panic!("torn tail was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(file.metadata().unwrap().len(), original_len);

        drop(file);
        fs::remove_file(path).unwrap();
    }
}
