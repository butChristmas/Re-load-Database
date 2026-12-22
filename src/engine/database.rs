use std::io;
use std::path::Path;

use super::coordinator::Coordinator;
use super::operations::Mutation;
use crate::backup::restore_encrypted_backup;

/// A local, single-file key-value database.
///
/// The current format is in beta. Scoped internal security reviews identified
/// unresolved risks; it has not been cleared for production use.
pub struct Database {
    coordinator: Coordinator,
}

impl Database {
    /// Explicitly closes the database and releases its file handle and lock.
    ///
    /// The database cannot be used after this call. Rust's normal drop behavior
    /// also closes the handle, but `close` makes lifecycle intent explicit.
    pub fn close(self) -> io::Result<()> {
        drop(self);
        Ok(())
    }

    /// Creates a new encrypted database and obtains its exclusive file lock.
    pub fn create_encrypted(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        Ok(Self {
            coordinator: Coordinator::create_encrypted(path, password)?,
        })
    }

    /// Opens an encrypted database and obtains its exclusive file lock.
    pub fn open_encrypted(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        Ok(Self {
            coordinator: Coordinator::open_encrypted(path, password)?,
        })
    }

    /// Restores an encrypted backup without modifying its source file.
    ///
    /// The destination must not already exist. The restored file is validated
    /// before the destination is released for use.
    pub fn restore_encrypted_backup(
        backup_path: impl AsRef<Path>,
        destination: impl AsRef<Path>,
        password: &str,
    ) -> io::Result<()> {
        restore_encrypted_backup(backup_path, destination, password)
    }

    /// Verifies the on-disk frames against the open header and in-memory state.
    ///
    /// Unlike opening a database, this check does not repair an incomplete tail.
    pub fn verify_integrity(&mut self) -> io::Result<()> {
        self.coordinator.verify_integrity()
    }

    /// Returns the value for `key`, if one exists.
    pub fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.coordinator.get(key)
    }

    /// Returns records whose keys begin with `prefix`, in bytewise key order.
    pub fn scan_prefix<'a>(
        &'a self,
        prefix: &[u8],
    ) -> impl Iterator<Item = (&'a [u8], &'a [u8])> + 'a {
        self.coordinator.scan_prefix(prefix)
    }

    /// Inserts or replaces a key.
    pub fn put(&mut self, key: &[u8], value: &[u8]) -> io::Result<()> {
        self.write_batch([Mutation::Put {
            key: key.to_vec(),
            value: value.to_vec(),
        }])
    }

    /// Removes a key. Removing a missing key succeeds.
    pub fn delete(&mut self, key: &[u8]) -> io::Result<()> {
        self.write_batch([Mutation::Delete { key: key.to_vec() }])
    }

    /// Applies all mutations as one durable journal transaction.
    ///
    /// An empty batch is a no-op. Validation occurs before any file write.
    pub fn write_batch(&mut self, mutations: impl IntoIterator<Item = Mutation>) -> io::Result<()> {
        self.coordinator.write_batch(mutations)
    }

    /// Writes and verifies an encrypted byte-for-byte backup.
    ///
    /// The destination must not already exist. Use
    /// [`Database::restore_encrypted_backup`] to restore a verified backup.
    pub fn backup_to(&mut self, destination: impl AsRef<Path>) -> io::Result<()> {
        self.coordinator.backup_to(destination)
    }

    /// Writes a compacted encrypted copy containing only current records.
    ///
    /// The source database remains unchanged, the destination must not exist,
    /// and the copy retains the source database's encryption header.
    pub fn compact_copy_to(&mut self, destination: impl AsRef<Path>) -> io::Result<()> {
        self.coordinator.compact_copy_to(destination)
    }

    /// Writes a compacted copy encrypted with a newly generated key.
    ///
    /// The source database remains unchanged and the destination must not
    /// exist. The new copy opens with `new_password`, not the source password.
    pub fn rekeyed_copy_to(
        &mut self,
        destination: impl AsRef<Path>,
        new_password: &str,
    ) -> io::Result<()> {
        self.coordinator.rekeyed_copy_to(destination, new_password)
    }

    /// Returns the number of records currently present.
    pub fn len(&self) -> usize {
        self.coordinator.len()
    }

    /// Returns whether the database contains no records.
    pub fn is_empty(&self) -> bool {
        self.coordinator.is_empty()
    }
}
