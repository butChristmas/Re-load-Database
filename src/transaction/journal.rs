use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use super::policy::ResourcePolicy;
use crate::backup::write_backup;
use crate::crypto::DataKey;
use crate::index::IndexManager;
use crate::recovery::{recover, verify_with_policy};
use crate::storage::file_manager::cleanup_created_file;
use crate::storage::format::{
    self, Header, MAX_FRAME_LEN, MAX_KEY_LEN, MAX_OPERATIONS, MAX_VALUE_LEN,
};
use crate::storage::LockedFile;
use crate::storage::Operation;

pub(crate) struct Journal {
    file: LockedFile,
    records: IndexManager,
    sequence: u64,
    poisoned: bool,
    header: Header,
    key: DataKey,
    policy: ResourcePolicy,
}

impl Journal {
    pub(crate) fn create_encrypted(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        Self::create_encrypted_with_policy(path, password, ResourcePolicy::DEFAULT)
    }

    fn create_encrypted_with_policy(
        path: impl AsRef<Path>,
        password: &str,
        policy: ResourcePolicy,
    ) -> io::Result<Self> {
        policy.minimum_file_len()?;
        let path = path.as_ref();
        if path.try_exists()? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "database file already exists",
            ));
        }
        let (header, key) = format::make_header(password)?;
        let mut file = LockedFile::create_new(path)?;
        let initialize = (|| {
            file.write_all(&header)?;
            file.sync_all()?;
            file.seek(SeekFrom::End(0))?;
            Ok(())
        })();
        if let Err(error) = initialize {
            return Err(cleanup_created_file(
                file,
                error,
                "incomplete database file",
            ));
        }

        Ok(Self {
            file,
            records: IndexManager::new(),
            sequence: 0,
            poisoned: false,
            header,
            key,
            policy,
        })
    }

    pub(crate) fn open_encrypted(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        Self::open_encrypted_with_policy(path, password, ResourcePolicy::DEFAULT)
    }

    fn open_encrypted_with_policy(
        path: impl AsRef<Path>,
        password: &str,
        policy: ResourcePolicy,
    ) -> io::Result<Self> {
        let mut file = LockedFile::open(path)?;
        policy.check_file_len(file.metadata()?.len())?;
        let (header, key) = format::read_header(&mut file, password)?;
        let (records, sequence) = recover(&mut file, &header, &key, policy)?;
        file.seek(SeekFrom::End(0))?;

        Ok(Self {
            file,
            records,
            sequence,
            poisoned: false,
            header,
            key,
            policy,
        })
    }

    pub(crate) fn records(&self) -> &IndexManager {
        &self.records
    }

    pub(crate) fn verify_integrity(&mut self) -> io::Result<()> {
        let result = (|| {
            self.file.seek(SeekFrom::Start(0))?;
            let mut stored_header = [0; crate::storage::format::HEADER_LEN];
            self.file.read_exact(&mut stored_header)?;
            if stored_header != self.header {
                return Err(invalid_data("database header differs from the open state"));
            }

            let (records, sequence) =
                verify_with_policy(&mut self.file, &self.header, &self.key, self.policy)?;
            if sequence != self.sequence || records != self.records {
                return Err(invalid_data(
                    "database contents differ from the open in-memory state",
                ));
            }
            self.file.seek(SeekFrom::End(0))?;
            Ok(())
        })();

        if result.is_err() {
            self.poisoned = true;
        }
        result
    }

    pub(crate) fn commit(&mut self, operations: Vec<Operation>) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other(
                "database write state is uncertain; close and reopen the database",
            ));
        }
        if operations.is_empty() {
            return Ok(());
        }
        validate_operations(&operations)?;

        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| invalid_data("transaction sequence overflow"))?;
        let frame = format::encode_frame(sequence, &operations, &self.key, &self.header)?;

        let current_len = self.file.metadata()?.len();
        self.policy.check_file_len(current_len)?;
        let resulting_file_len = current_len
            .checked_add(frame.len() as u64)
            .ok_or_else(|| invalid_input("v2 journal size overflow"))?;
        self.policy.check_file_len(resulting_file_len)?;

        let (current_count, current_payload) = self.records.stats();
        let prepared = self
            .records
            .prepare(operations)
            .ok_or_else(|| invalid_input("live-state accounting overflow"))?;
        let (next_count, next_payload) = prepared.stats();
        self.policy.check_live(next_count, next_payload)?;
        let old_charge = self.policy.check_live(current_count, current_payload)?;
        let delta_charge = prepared
            .delta_charge()
            .ok_or_else(|| invalid_input("recovery charge overflow"))?;
        let staged_key_charge = prepared
            .staged_key_charge()
            .ok_or_else(|| invalid_input("recovery charge overflow"))?;
        self.policy.check_commit_charge(
            old_charge,
            frame.len(),
            delta_charge,
            staged_key_charge,
        )?;
        self.file.seek(SeekFrom::End(0))?;

        self.records.stage(&prepared);
        if let Err(error) = self.file.write_all(&frame) {
            self.records.discard_staged(&prepared);
            self.poisoned = true;
            return Err(error);
        }
        if let Err(error) = self.file.sync_all() {
            self.records.discard_staged(&prepared);
            self.poisoned = true;
            return Err(error);
        }

        self.records.publish(prepared);
        self.sequence = sequence;
        Ok(())
    }

    pub(crate) fn backup_to(&mut self, destination: impl AsRef<Path>) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other(
                "database write state is uncertain; close and reopen the database",
            ));
        }

        self.verify_integrity()?;

        let destination = destination.as_ref();
        let mut backup = write_backup(&mut self.file, destination)?;

        let validation = (|| {
            let mut stored_header = [0; crate::storage::format::HEADER_LEN];
            backup.seek(SeekFrom::Start(0))?;
            backup.read_exact(&mut stored_header)?;
            if stored_header != self.header {
                return Err(invalid_data("backup header differs from the open state"));
            }

            let (records, sequence) =
                verify_with_policy(&mut backup, &self.header, &self.key, self.policy)?;
            if sequence != self.sequence || records != self.records {
                return Err(invalid_data(
                    "backup contents differ from the open in-memory state",
                ));
            }
            Ok(())
        })();

        if let Err(error) = validation {
            return Err(cleanup_created_file(backup, error, "invalid backup"));
        }
        Ok(())
    }

    pub(crate) fn compact_copy_to(&mut self, destination: impl AsRef<Path>) -> io::Result<()> {
        self.verify_copy_source()?;
        self.write_copy_to(destination, self.header, &self.key)
    }

    pub(crate) fn rekeyed_copy_to(
        &mut self,
        destination: impl AsRef<Path>,
        new_password: &str,
    ) -> io::Result<()> {
        self.verify_copy_source()?;
        let (header, key) = format::make_header(new_password)?;
        self.write_copy_to(destination, header, &key)
    }

    fn verify_copy_source(&mut self) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other(
                "database write state is uncertain; close and reopen the database",
            ));
        }
        self.verify_integrity()
    }

    fn write_copy_to(
        &self,
        destination: impl AsRef<Path>,
        header: Header,
        key: &DataKey,
    ) -> io::Result<()> {
        let destination = destination.as_ref();
        let mut compacted = LockedFile::create_new(destination)?;
        let result =
            self.write_compacted(&mut compacted, &header, key)
                .and_then(|expected_sequence| {
                    compacted.seek(SeekFrom::Start(0))?;
                    let mut stored_header = [0; crate::storage::format::HEADER_LEN];
                    compacted.read_exact(&mut stored_header)?;
                    if stored_header != header {
                        return Err(invalid_data("encrypted copy header differs from expected"));
                    }

                    let (records, sequence) =
                        verify_with_policy(&mut compacted, &header, key, self.policy)?;
                    if sequence != expected_sequence || records != self.records {
                        return Err(invalid_data(
                            "encrypted copy contents differ from expected database state",
                        ));
                    }
                    Ok(())
                });
        if let Err(error) = result {
            return Err(cleanup_created_file(
                compacted,
                error,
                "incomplete encrypted copy",
            ));
        }
        Ok(())
    }

    fn write_compacted(
        &self,
        output: &mut LockedFile,
        header: &Header,
        key: &DataKey,
    ) -> io::Result<u64> {
        output.write_all(header)?;
        let mut sequence = 0;
        let mut body_len = 12;
        let mut operations = Vec::new();

        for (record_key, value) in self.records.iter() {
            let operation_len = 9 + record_key.len() + value.len();
            if operation_len + 12 > MAX_FRAME_LEN {
                return Err(invalid_input(
                    "record exceeds the maximum compacted transaction size",
                ));
            }
            if operations.len() == MAX_OPERATIONS || body_len + operation_len > MAX_FRAME_LEN {
                write_compacted_frame(output, header, key, &mut sequence, &mut operations)?;
                body_len = 12;
            }

            body_len += operation_len;
            operations.push(Operation::Put {
                key: record_key.to_vec(),
                value: value.to_vec(),
            });
        }

        if !operations.is_empty() {
            write_compacted_frame(output, header, key, &mut sequence, &mut operations)?;
        }
        output.sync_all()?;
        Ok(sequence)
    }
}

fn write_compacted_frame(
    output: &mut LockedFile,
    header: &Header,
    key: &DataKey,
    sequence: &mut u64,
    operations: &mut Vec<Operation>,
) -> io::Result<()> {
    *sequence = sequence
        .checked_add(1)
        .ok_or_else(|| invalid_data("transaction sequence overflow"))?;
    let frame = format::encode_frame(*sequence, operations, key, header)?;
    output.write_all(&frame)?;
    operations.clear();
    Ok(())
}

fn validate_operations(operations: &[Operation]) -> io::Result<()> {
    if operations.len() > MAX_OPERATIONS {
        return Err(invalid_input("too many operations in one transaction"));
    }
    for operation in operations {
        let (key, value_len) = match operation {
            Operation::Put { key, value } => (key.as_slice(), Some(value.len())),
            Operation::Delete { key } => (key.as_slice(), None),
        };
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            return Err(invalid_input("key length is outside the supported range"));
        }
        if value_len.is_some_and(|len| len > MAX_VALUE_LEN) {
            return Err(invalid_input("value exceeds the maximum supported size"));
        }
    }
    Ok(())
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod journal_tests;
