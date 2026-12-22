use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use re_load_database::{Database, Mutation};

static NEXT_FILE_ID: AtomicU64 = AtomicU64::new(0);
const TEST_PASSWORD: &str = "correct horse battery staple";

struct TestFile(PathBuf);

impl TestFile {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("re-load-database-{}-{id}.db", std::process::id()));
        let _ = fs::remove_file(&path);
        Self(path)
    }

    fn path(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn open_db(file: &TestFile) -> Database {
    if file.path().exists() {
        Database::open_encrypted(file.path(), TEST_PASSWORD).unwrap()
    } else {
        Database::create_encrypted(file.path(), TEST_PASSWORD).unwrap()
    }
}

#[test]
fn persists_put_and_delete_across_reopen() {
    let file = TestFile::new();
    {
        let mut db = open_db(&file);
        db.put(b"alpha", b"one").unwrap();
        db.put(b"empty", b"").unwrap();
        db.delete(b"missing").unwrap();
        db.delete(b"alpha").unwrap();
    }

    let db = open_db(&file);
    assert_eq!(db.get(b"alpha"), None);
    assert_eq!(db.get(b"empty"), Some(&b""[..]));
    assert_eq!(db.len(), 1);
}

#[test]
fn verifies_current_disk_state_without_modifying_it() {
    let file = TestFile::new();
    let mut db = open_db(&file);
    db.put(b"checked", b"state").unwrap();
    let original_len = fs::metadata(file.path()).unwrap().len();

    db.verify_integrity().unwrap();

    assert_eq!(fs::metadata(file.path()).unwrap().len(), original_len);
    assert_eq!(db.get(b"checked"), Some(&b"state"[..]));
}

#[test]
fn creates_a_verified_encrypted_backup_that_can_be_opened() {
    let file = TestFile::new();
    let backup = TestFile::new();
    {
        let mut db = open_db(&file);
        db.put(b"backup-key", b"backup-value").unwrap();
        db.backup_to(backup.path()).unwrap();

        let error = db.backup_to(backup.path()).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    }

    let db = Database::open_encrypted(backup.path(), TEST_PASSWORD).unwrap();
    assert_eq!(db.get(b"backup-key"), Some(&b"backup-value"[..]));
}

#[test]
fn restores_a_backup_without_changing_the_source() {
    let database = TestFile::new();
    let backup = TestFile::new();
    let restored = TestFile::new();
    {
        let mut db = open_db(&database);
        db.put(b"restore-key", b"restore-value").unwrap();
        db.backup_to(backup.path()).unwrap();
    }
    let backup_bytes = fs::read(backup.path()).unwrap();

    Database::restore_encrypted_backup(backup.path(), restored.path(), TEST_PASSWORD).unwrap();

    assert_eq!(fs::read(backup.path()).unwrap(), backup_bytes);
    let db = Database::open_encrypted(restored.path(), TEST_PASSWORD).unwrap();
    assert_eq!(db.get(b"restore-key"), Some(&b"restore-value"[..]));
}

#[cfg(unix)]
#[test]
fn corrupted_open_source_fails_integrity_and_backup_without_creating_destination() {
    let file = TestFile::new();
    let backup = TestFile::new();
    let mut db = open_db(&file);
    db.put(b"corrupt-me", b"synthetic-value").unwrap();

    let mut handle = OpenOptions::new()
        .read(true)
        .write(true)
        .open(file.path())
        .unwrap();
    handle.seek(SeekFrom::End(-1)).unwrap();
    let mut byte = [0];
    handle.read_exact(&mut byte).unwrap();
    handle.seek(SeekFrom::End(-1)).unwrap();
    handle.write_all(&[byte[0] ^ 0xff]).unwrap();
    handle.sync_all().unwrap();
    drop(handle);

    let integrity_error = db.verify_integrity().unwrap_err();
    assert_eq!(integrity_error.kind(), std::io::ErrorKind::InvalidData);

    let backup_error = db.backup_to(backup.path()).unwrap_err();
    assert_eq!(backup_error.kind(), std::io::ErrorKind::InvalidData);
    assert!(!backup.path().exists());
}

#[test]
fn restore_rejects_a_valid_backup_with_an_appended_torn_suffix() {
    let database = TestFile::new();
    let backup = TestFile::new();
    let restored = TestFile::new();
    {
        let mut db = open_db(&database);
        db.put(b"restore-key", b"synthetic-value").unwrap();
        db.backup_to(backup.path()).unwrap();
    }

    OpenOptions::new()
        .append(true)
        .open(backup.path())
        .unwrap()
        .write_all(&[0x10, 0x00, 0x00])
        .unwrap();
    let source_bytes = fs::read(backup.path()).unwrap();

    let error = Database::restore_encrypted_backup(backup.path(), restored.path(), TEST_PASSWORD)
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(!restored.path().exists());
    assert_eq!(fs::read(backup.path()).unwrap(), source_bytes);
}

#[test]
fn removes_restore_destination_when_validation_fails() {
    let database = TestFile::new();
    let backup = TestFile::new();
    let restored = TestFile::new();
    {
        let mut db = open_db(&database);
        db.backup_to(backup.path()).unwrap();
    }

    let error = Database::restore_encrypted_backup(
        backup.path(),
        restored.path(),
        "different sufficiently long password",
    )
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(!restored.path().exists());
}

#[test]
fn restore_does_not_overwrite_an_existing_destination() {
    let database = TestFile::new();
    let backup = TestFile::new();
    let restored = TestFile::new();
    {
        let mut db = open_db(&database);
        db.backup_to(backup.path()).unwrap();
    }
    fs::write(restored.path(), b"preserve existing file").unwrap();

    let error = Database::restore_encrypted_backup(backup.path(), restored.path(), TEST_PASSWORD)
        .unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(
        fs::read(restored.path()).unwrap(),
        b"preserve existing file"
    );
}

#[test]
fn scans_prefixes_in_bytewise_key_order() {
    let file = TestFile::new();
    let mut db = open_db(&file);
    db.put(b"ab2", b"second").unwrap();
    db.put(b"aa", b"other").unwrap();
    db.put(b"ab1", b"first").unwrap();

    let rows = db
        .scan_prefix(b"ab")
        .map(|(key, value)| (key.to_vec(), value.to_vec()))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        vec![
            (b"ab1".to_vec(), b"first".to_vec()),
            (b"ab2".to_vec(), b"second".to_vec()),
        ]
    );
}

#[test]
fn creates_a_compacted_copy_with_only_current_records() {
    let file = TestFile::new();
    let compacted = TestFile::new();
    {
        let mut db = open_db(&file);
        for version in 0..32 {
            let value = format!("version-{version}");
            db.put(b"changing", value.as_bytes()).unwrap();
        }
        db.put(b"removed", b"temporary").unwrap();
        db.delete(b"removed").unwrap();

        let original_len = fs::metadata(file.path()).unwrap().len();
        db.compact_copy_to(compacted.path()).unwrap();
        assert!(fs::metadata(compacted.path()).unwrap().len() < original_len);
        assert_eq!(db.get(b"changing"), Some(&b"version-31"[..]));
        assert_eq!(db.get(b"removed"), None);
    }

    let db = open_db(&file);
    assert_eq!(db.get(b"changing"), Some(&b"version-31"[..]));
    assert_eq!(db.get(b"removed"), None);
    drop(db);

    let compacted_db = Database::open_encrypted(compacted.path(), TEST_PASSWORD).unwrap();
    assert_eq!(compacted_db.get(b"changing"), Some(&b"version-31"[..]));
    assert_eq!(compacted_db.get(b"removed"), None);
}

#[test]
fn creates_a_compacted_copy_with_a_rotated_encryption_key() {
    let file = TestFile::new();
    let rekeyed = TestFile::new();
    {
        let mut db = open_db(&file);
        db.put(b"rotate", b"preserve").unwrap();
        db.rekeyed_copy_to(&rekeyed.0, "new correct horse battery staple")
            .unwrap();
    }

    let original = Database::open_encrypted(&file.0, TEST_PASSWORD).unwrap();
    assert_eq!(original.get(b"rotate"), Some(&b"preserve"[..]));
    drop(original);

    let rekeyed_db =
        Database::open_encrypted(&rekeyed.0, "new correct horse battery staple").unwrap();
    assert_eq!(rekeyed_db.get(b"rotate"), Some(&b"preserve"[..]));
    drop(rekeyed_db);

    let error = match Database::open_encrypted(&rekeyed.0, TEST_PASSWORD) {
        Ok(_) => panic!("source passphrase unexpectedly opened the rekeyed copy"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn batch_is_committed_as_one_recoverable_transaction() {
    let file = TestFile::new();
    {
        let mut db = open_db(&file);
        db.write_batch([
            Mutation::Put {
                key: b"first".to_vec(),
                value: b"1".to_vec(),
            },
            Mutation::Put {
                key: b"second".to_vec(),
                value: b"2".to_vec(),
            },
            Mutation::Delete {
                key: b"missing".to_vec(),
            },
        ])
        .unwrap();
    }

    let db = open_db(&file);
    assert_eq!(db.get(b"first"), Some(&b"1"[..]));
    assert_eq!(db.get(b"second"), Some(&b"2"[..]));
}

#[test]
fn rejects_invalid_batch_before_writing_any_operation() {
    let file = TestFile::new();
    let mut db = open_db(&file);
    let error = db
        .write_batch([
            Mutation::Put {
                key: b"valid".to_vec(),
                value: b"value".to_vec(),
            },
            Mutation::Put {
                key: Vec::new(),
                value: b"invalid".to_vec(),
            },
        ])
        .unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(db.is_empty());
}

#[test]
fn recovers_by_discarding_an_incomplete_final_frame() {
    let file = TestFile::new();
    {
        let mut db = open_db(&file);
        db.put(b"durable", b"value").unwrap();
    }

    OpenOptions::new()
        .append(true)
        .open(file.path())
        .unwrap()
        .write_all(&[0x10, 0x00, 0x00, 0x00, 0x01, 0x02])
        .unwrap();

    {
        let mut db = open_db(&file);
        assert_eq!(db.get(b"durable"), Some(&b"value"[..]));
        db.put(b"after-recovery", b"works").unwrap();
    }
    let db = open_db(&file);
    assert_eq!(db.get(b"after-recovery"), Some(&b"works"[..]));
}

#[test]
fn rejects_a_corrupted_complete_transaction() {
    let file = TestFile::new();
    {
        let mut db = open_db(&file);
        db.put(b"key", b"value").unwrap();
    }

    let mut handle = OpenOptions::new()
        .read(true)
        .write(true)
        .open(file.path())
        .unwrap();
    handle.seek(SeekFrom::End(-1)).unwrap();
    let mut byte = [0];
    handle.read_exact(&mut byte).unwrap();
    handle.seek(SeekFrom::End(-1)).unwrap();
    handle.write_all(&[byte[0] ^ 0xff]).unwrap();
    handle.sync_all().unwrap();

    let error = match Database::open_encrypted(file.path(), TEST_PASSWORD) {
        Ok(_) => panic!("corrupted transaction was accepted"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn only_one_database_handle_can_hold_the_file_lock() {
    let file = TestFile::new();
    let db = open_db(&file);

    let error = match Database::open_encrypted(file.path(), TEST_PASSWORD) {
        Ok(_) => panic!("second database handle unexpectedly acquired the lock"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    db.close().unwrap();

    Database::open_encrypted(file.path(), TEST_PASSWORD).unwrap();
}

#[test]
fn rejects_an_invalid_header() {
    let file = TestFile::new();
    drop(open_db(&file));

    let mut handle = OpenOptions::new()
        .read(true)
        .write(true)
        .open(file.path())
        .unwrap();
    handle.seek(SeekFrom::Start(0)).unwrap();
    handle.write_all(b"NOTADB!!").unwrap();
    handle.sync_all().unwrap();

    let error = match Database::open_encrypted(file.path(), TEST_PASSWORD) {
        Ok(_) => panic!("invalid header was accepted"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn database_file_does_not_contain_plaintext_records() {
    let file = TestFile::new();
    let key = b"highly distinct test key";
    let value = b"highly distinct test value";
    let mut db = open_db(&file);
    db.put(key, value).unwrap();
    drop(db);

    let bytes = fs::read(file.path()).unwrap();
    assert!(!bytes.windows(key.len()).any(|window| window == key));
    assert!(!bytes.windows(value.len()).any(|window| window == value));
}

#[test]
fn rejects_wrong_passphrase_for_empty_database() {
    let file = TestFile::new();
    drop(open_db(&file));

    let error = match Database::open_encrypted(file.path(), "wrong passphrase value") {
        Ok(_) => panic!("incorrect passphrase was accepted"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn rejects_weak_passphrase_without_creating_a_file() {
    let file = TestFile::new();
    let error = match Database::create_encrypted(file.path(), "too short") {
        Ok(_) => panic!("weak passphrase was accepted"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(!file.path().exists());
}

#[test]
fn refuses_to_overwrite_an_existing_database() {
    let file = TestFile::new();
    drop(open_db(&file));

    let error = match Database::create_encrypted(file.path(), TEST_PASSWORD) {
        Ok(_) => panic!("existing database was overwritten"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
}
