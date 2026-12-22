use std::fs::{self};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::Journal;
use crate::storage::Operation;
use crate::transaction::ResourcePolicy;

fn temp_dir(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "rld-v2-journal-{name}-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn corrupt_first_frame_byte(journal: &mut Journal) {
    let offset = crate::storage::format::HEADER_LEN as u64 + 4 + crate::crypto::NONCE_LEN as u64;
    journal.file.seek(SeekFrom::Start(offset)).unwrap();
    let mut byte = [0];
    journal.file.read_exact(&mut byte).unwrap();
    journal.file.seek(SeekFrom::Start(offset)).unwrap();
    journal.file.write_all(&[byte[0] ^ 0x80]).unwrap();
    journal.file.sync_all().unwrap();
}

fn small_policy() -> ResourcePolicy {
    ResourcePolicy {
        max_journal_bytes: 1024,
        max_live_records: 50_000,
        max_live_payload_bytes: 128 * 1024 * 1024,
        max_recovery_charge: 512 * 1024 * 1024,
    }
}

#[test]
fn journal_limit_is_inclusive_and_rejection_changes_neither_file_nor_state() {
    let dir = temp_dir("journal-limit");
    let path = dir.join("database.rld");
    let (header, key) = crate::storage::format::make_header("test-password").unwrap();
    let frame = crate::storage::format::encode_frame(
        1,
        &[Operation::Put {
            key: b"a".to_vec(),
            value: b"v".to_vec(),
        }],
        &key,
        &header,
    )
    .unwrap();
    let maximum = (header.len() + frame.len()) as u64;
    let policy = ResourcePolicy {
        max_journal_bytes: maximum,
        ..small_policy()
    };
    let mut journal =
        Journal::create_encrypted_with_policy(&path, "test-password", policy).unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"a".to_vec(),
            value: b"v".to_vec(),
        }])
        .unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), maximum);
    assert_eq!(journal.records().get(b"a"), Some(&b"v"[..]));

    let error = journal
        .commit(vec![Operation::Put {
            key: b"b".to_vec(),
            value: b"w".to_vec(),
        }])
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(fs::metadata(&path).unwrap().len(), maximum);
    assert_eq!(journal.records().len(), 1);
    assert_eq!(journal.records().get(b"a"), Some(&b"v"[..]));
    assert_eq!(journal.records().get(b"b"), None);
    drop(journal);

    let reopened = Journal::open_encrypted_with_policy(&path, "test-password", policy).unwrap();
    assert_eq!(reopened.records().get(b"a"), Some(&b"v"[..]));
    drop(reopened);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn replacement_delete_and_repeated_key_accounting_uses_final_live_state() {
    let dir = temp_dir("live-accounting");
    let path = dir.join("database.rld");
    let policy = ResourcePolicy {
        max_live_records: 1,
        max_live_payload_bytes: 4,
        ..small_policy()
    };
    let mut journal =
        Journal::create_encrypted_with_policy(&path, "test-password", policy).unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"a".to_vec(),
            value: b"xyz".to_vec(),
        }])
        .unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"a".to_vec(),
            value: b"qrs".to_vec(),
        }])
        .unwrap();
    journal
        .commit(vec![
            Operation::Delete {
                key: b"missing".to_vec(),
            },
            Operation::Delete { key: b"a".to_vec() },
            Operation::Put {
                key: b"b".to_vec(),
                value: b"xy".to_vec(),
            },
            Operation::Put {
                key: b"b".to_vec(),
                value: b"z".to_vec(),
            },
        ])
        .unwrap();
    assert_eq!(journal.records().stats(), (1, 2));
    assert_eq!(journal.records().get(b"b"), Some(&b"z"[..]));

    let old_len = fs::metadata(&path).unwrap().len();
    let error = journal
        .commit(vec![Operation::Put {
            key: b"a".to_vec(),
            value: b"x".to_vec(),
        }])
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(fs::metadata(&path).unwrap().len(), old_len);
    assert_eq!(journal.records().stats(), (1, 2));
    assert_eq!(journal.records().get(b"a"), None);
    assert_eq!(journal.records().get(b"b"), Some(&b"z"[..]));
    drop(journal);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn live_payload_limit_accounts_for_replacement_and_delete_before_add() {
    let dir = temp_dir("payload-accounting");
    let path = dir.join("database.rld");
    let policy = ResourcePolicy {
        max_live_records: 2,
        max_live_payload_bytes: 4,
        ..small_policy()
    };
    let mut journal =
        Journal::create_encrypted_with_policy(&path, "test-password", policy).unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"a".to_vec(),
            value: b"xyz".to_vec(),
        }])
        .unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"a".to_vec(),
            value: b"x".to_vec(),
        }])
        .unwrap();

    let old_len = fs::metadata(&path).unwrap().len();
    let error = journal
        .commit(vec![Operation::Put {
            key: b"b".to_vec(),
            value: b"xyz".to_vec(),
        }])
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(fs::metadata(&path).unwrap().len(), old_len);
    assert_eq!(journal.records().stats(), (1, 2));
    assert_eq!(journal.records().get(b"a"), Some(&b"x"[..]));

    journal
        .commit(vec![
            Operation::Delete { key: b"a".to_vec() },
            Operation::Put {
                key: b"b".to_vec(),
                value: b"xyz".to_vec(),
            },
        ])
        .unwrap();
    assert_eq!(journal.records().stats(), (1, 4));
    assert_eq!(journal.records().get(b"b"), Some(&b"xyz"[..]));
    drop(journal);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn staged_delta_is_invisible_until_prepared_publication() {
    let mut index = crate::index::IndexManager::new();
    let initial = index
        .prepare(vec![Operation::Put {
            key: b"key".to_vec(),
            value: b"old".to_vec(),
        }])
        .unwrap();
    index.stage(&initial);
    index.publish(initial);

    let prepared = index
        .prepare(vec![Operation::Put {
            key: b"key".to_vec(),
            value: b"new".to_vec(),
        }])
        .unwrap();
    index.stage(&prepared);
    assert_eq!(index.get(b"key"), Some(&b"old"[..]));
    index.publish(prepared);
    assert_eq!(index.get(b"key"), Some(&b"new"[..]));
    assert_eq!(index.stats(), (1, 6));
}

#[test]
fn over_limit_recovery_rejects_before_torn_tail_repair() {
    let dir = temp_dir("recovery-limits");
    let path = dir.join("database.rld");
    let mut journal = Journal::create_encrypted(&path, "test-password").unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"a".to_vec(),
            value: b"one".to_vec(),
        }])
        .unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"b".to_vec(),
            value: b"two".to_vec(),
        }])
        .unwrap();
    drop(journal);

    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    file.write_all(&[0x10, 0, 0, 0, 1, 2]).unwrap();
    file.sync_all().unwrap();
    drop(file);
    let original_len = fs::metadata(&path).unwrap().len();

    let policy = ResourcePolicy {
        max_live_records: 1,
        ..small_policy()
    };
    let error = Journal::open_encrypted_with_policy(&path, "test-password", policy)
        .err()
        .unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(fs::metadata(&path).unwrap().len(), original_len);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn oversized_journal_is_rejected_before_tail_repair() {
    let dir = temp_dir("oversized-open");
    let path = dir.join("database.rld");
    let mut journal = Journal::create_encrypted(&path, "test-password").unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"key".to_vec(),
            value: b"value".to_vec(),
        }])
        .unwrap();
    drop(journal);
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    file.write_all(&[0x10, 0, 0, 0, 1, 2]).unwrap();
    file.sync_all().unwrap();
    drop(file);

    let original_len = fs::metadata(&path).unwrap().len();
    let policy = ResourcePolicy {
        max_journal_bytes: original_len - 1,
        ..small_policy()
    };
    let error = Journal::open_encrypted_with_policy(&path, "test-password", policy)
        .err()
        .unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(fs::metadata(&path).unwrap().len(), original_len);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn corrupted_open_file_is_poisoned_and_commit_does_not_append() {
    let dir = temp_dir("corrupt-verify");
    let database_path = dir.join("database.rld");
    let mut journal = Journal::create_encrypted(&database_path, "test-password").unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"key".to_vec(),
            value: b"value".to_vec(),
        }])
        .unwrap();

    let original_len = fs::metadata(&database_path).unwrap().len();
    corrupt_first_frame_byte(&mut journal);

    assert!(journal.verify_integrity().is_err());
    assert!(journal
        .commit(vec![Operation::Put {
            key: b"other".to_vec(),
            value: b"bytes".to_vec(),
        }])
        .is_err());
    assert_eq!(fs::metadata(&database_path).unwrap().len(), original_len);

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn backup_is_refused_after_verify_poisoning() {
    let dir = temp_dir("poisoned-backup");
    let database_path = dir.join("database.rld");
    let destination = dir.join("backup.rld");
    let mut journal = Journal::create_encrypted(&database_path, "test-password").unwrap();
    journal
        .commit(vec![Operation::Put {
            key: b"key".to_vec(),
            value: b"value".to_vec(),
        }])
        .unwrap();

    corrupt_first_frame_byte(&mut journal);

    assert!(journal.verify_integrity().is_err());
    assert!(journal.backup_to(&destination).is_err());
    assert!(!destination.try_exists().unwrap());

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn compacted_copies_are_refused_when_the_open_journal_is_corrupted() {
    let dir = temp_dir("corrupt-copies");
    let compacted_path = dir.join("compacted.rld");
    let rekeyed_path = dir.join("rekeyed.rld");

    let mut compacted_journal =
        Journal::create_encrypted(dir.join("compact-source.rld"), "test-password").unwrap();
    compacted_journal
        .commit(vec![Operation::Put {
            key: b"key".to_vec(),
            value: b"value".to_vec(),
        }])
        .unwrap();
    corrupt_first_frame_byte(&mut compacted_journal);

    assert!(compacted_journal.compact_copy_to(&compacted_path).is_err());
    assert!(!compacted_path.exists());

    let mut rekeyed_journal =
        Journal::create_encrypted(dir.join("rekey-source.rld"), "test-password").unwrap();
    rekeyed_journal
        .commit(vec![Operation::Put {
            key: b"key".to_vec(),
            value: b"value".to_vec(),
        }])
        .unwrap();
    corrupt_first_frame_byte(&mut rekeyed_journal);

    assert!(rekeyed_journal
        .rekeyed_copy_to(&rekeyed_path, "new-test-password")
        .is_err());
    assert!(!rekeyed_path.exists());

    drop(compacted_journal);
    drop(rekeyed_journal);
    let _ = fs::remove_dir_all(dir);
}
