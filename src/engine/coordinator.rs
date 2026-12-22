use std::io;
use std::path::Path;

use super::operations::Mutation;
use crate::storage::Operation;
use crate::transaction::TransactionManager;

pub(crate) struct Coordinator {
    transactions: TransactionManager,
}

impl Coordinator {
    pub(crate) fn create_encrypted(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        Ok(Self {
            transactions: TransactionManager::create_encrypted(path, password)?,
        })
    }

    pub(crate) fn open_encrypted(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        Ok(Self {
            transactions: TransactionManager::open_encrypted(path, password)?,
        })
    }

    pub(crate) fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.transactions.records().get(key)
    }

    pub(crate) fn verify_integrity(&mut self) -> io::Result<()> {
        self.transactions.verify_integrity()
    }

    pub(crate) fn scan_prefix<'a>(
        &'a self,
        prefix: &[u8],
    ) -> impl Iterator<Item = (&'a [u8], &'a [u8])> + 'a {
        self.transactions.records().scan_prefix(prefix)
    }

    pub(crate) fn write_batch(
        &mut self,
        mutations: impl IntoIterator<Item = Mutation>,
    ) -> io::Result<()> {
        let operations = mutations
            .into_iter()
            .map(|mutation| match mutation {
                Mutation::Put { key, value } => Operation::Put { key, value },
                Mutation::Delete { key } => Operation::Delete { key },
            })
            .collect();
        self.transactions.commit(operations)
    }

    pub(crate) fn backup_to(&mut self, destination: impl AsRef<Path>) -> io::Result<()> {
        self.transactions.backup_to(destination)
    }

    pub(crate) fn compact_copy_to(&mut self, destination: impl AsRef<Path>) -> io::Result<()> {
        self.transactions.compact_copy_to(destination)
    }

    pub(crate) fn rekeyed_copy_to(
        &mut self,
        destination: impl AsRef<Path>,
        new_password: &str,
    ) -> io::Result<()> {
        self.transactions.rekeyed_copy_to(destination, new_password)
    }

    pub(crate) fn len(&self) -> usize {
        self.transactions.records().len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.transactions.records().is_empty()
    }
}
