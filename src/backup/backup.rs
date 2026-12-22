use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::storage::file_manager::cleanup_created_file;
use crate::storage::LockedFile;
use crate::transaction::ResourcePolicy;

use super::verification::verify_copy;

pub(crate) fn write_backup(
    source: &mut File,
    destination: impl AsRef<Path>,
) -> io::Result<LockedFile> {
    let policy = ResourcePolicy::DEFAULT;
    policy.check_file_len(source.metadata()?.len())?;
    let destination = destination.as_ref();
    let mut backup = LockedFile::create_new(destination)?;
    let result = copy_and_verify(source, &mut backup, policy);

    if let Err(error) = result {
        return Err(cleanup_created_file(backup, error, "incomplete backup"));
    }

    Ok(backup)
}

pub(super) fn copy_and_verify(
    source: &mut File,
    backup: &mut LockedFile,
    policy: ResourcePolicy,
) -> io::Result<()> {
    let source_len = source.metadata()?.len();
    policy.check_file_len(source_len)?;
    source.seek(SeekFrom::Start(0))?;
    let mut bounded_source = (&mut *source).take(policy.max_journal_bytes.saturating_add(1));
    let copied_len = io::copy(&mut bounded_source, &mut **backup)?;
    policy.check_file_len(copied_len)?;
    if copied_len != source_len {
        return Err(invalid_data("backup length does not match the database"));
    }
    backup.sync_all()?;
    verify_copy(source, backup, source_len)?;
    source.seek(SeekFrom::End(0))?;
    backup.seek(SeekFrom::End(0))?;
    Ok(())
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
