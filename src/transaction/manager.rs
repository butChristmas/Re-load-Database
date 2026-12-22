use std::io;
use std::path::Path;

use super::journal::Journal;
use crate::index::IndexManager;
use crate::storage::Operation;

pub(crate) struct TransactionManager {
    journal: Journal,
}

impl TransactionManager {
    pub(crate) fn create_encrypted(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        Ok(Self {
            journal: Journal::create_encrypted(path, password)?,
        })
    }

    pub(crate) fn open_encrypted(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        Ok(Self {
            journal: Journal::open_encrypted(path, password)?,
        })
    }

    pub(crate) fn records(&self) -> &IndexManager {
        self.journal.records()
    }

    pub(crate) fn verify_integrity(&mut self) -> io::Result<()> {
        self.journal.verify_integrity()
    }

    pub(crate) fn commit(&mut self, operations: Vec<Operation>) -> io::Result<()> {
        self.journal.commit(operations)
    }

    pub(crate) fn backup_to(&mut self, destination: impl AsRef<Path>) -> io::Result<()> {
        self.journal.backup_to(destination)
    }

    pub(crate) fn compact_copy_to(&mut self, destination: impl AsRef<Path>) -> io::Result<()> {
        self.journal.compact_copy_to(destination)
    }

    pub(crate) fn rekeyed_copy_to(
        &mut self,
        destination: impl AsRef<Path>,
        new_password: &str,
    ) -> io::Result<()> {
        self.journal.rekeyed_copy_to(destination, new_password)
    }
}
