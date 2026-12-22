use std::io;
use std::path::Path;

use crate::recovery::verify_with_policy;
use crate::storage::file_manager::cleanup_created_file;
use crate::storage::format;
use crate::storage::LockedFile;
use crate::transaction::ResourcePolicy;

use super::implementation::copy_and_verify;

pub(crate) fn restore_encrypted_backup(
    backup_path: impl AsRef<Path>,
    destination: impl AsRef<Path>,
    password: &str,
) -> io::Result<()> {
    restore_encrypted_backup_with_policy(
        backup_path,
        destination,
        password,
        ResourcePolicy::DEFAULT,
    )
}

fn restore_encrypted_backup_with_policy(
    backup_path: impl AsRef<Path>,
    destination: impl AsRef<Path>,
    password: &str,
    policy: ResourcePolicy,
) -> io::Result<()> {
    let mut source = LockedFile::open(backup_path)?;
    policy.check_file_len(source.metadata()?.len())?;
    let destination = destination.as_ref();
    let mut restored = LockedFile::create_new(destination)?;

    let result = copy_and_verify(&mut source, &mut restored, policy)
        .and_then(|()| validate_restored(&mut restored, password, policy));
    if let Err(error) = result {
        return Err(cleanup_created_file(
            restored,
            error,
            "invalid restored database",
        ));
    }

    Ok(())
}

fn validate_restored(
    database: &mut LockedFile,
    password: &str,
    policy: ResourcePolicy,
) -> io::Result<()> {
    let (header, key) = format::read_header(database, password)?;
    let _ = verify_with_policy(database, &header, &key, policy)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::restore_encrypted_backup_with_policy;
    use crate::transaction::ResourcePolicy;

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

    fn test_path(label: &str) -> PathBuf {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "re-load-database-restore-{label}-{}-{id}.db",
            std::process::id()
        ))
    }

    #[test]
    fn oversized_backup_is_rejected_before_destination_creation() {
        let source = test_path("oversized-source");
        let destination = test_path("oversized-destination");
        fs::write(&source, b"larger than policy").unwrap();
        let policy = ResourcePolicy {
            max_journal_bytes: 4,
            ..ResourcePolicy::DEFAULT
        };

        let error =
            restore_encrypted_backup_with_policy(&source, &destination, "test-password", policy)
                .unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&source).unwrap(), b"larger than policy");
        assert!(!destination.exists());
        fs::remove_file(source).unwrap();
    }
}
