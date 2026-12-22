use std::io;

use crate::storage::format::{HEADER_LEN, MAX_OPERATIONS};

/// Runtime limits for v2. These values do not alter the on-disk format.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ResourcePolicy {
    pub(crate) max_journal_bytes: u64,
    pub(crate) max_live_records: usize,
    pub(crate) max_live_payload_bytes: usize,
    pub(crate) max_recovery_charge: usize,
}

impl ResourcePolicy {
    pub(crate) const DEFAULT: Self = Self {
        max_journal_bytes: 1024 * 1024 * 1024,
        max_live_records: 50_000,
        max_live_payload_bytes: 128 * 1024 * 1024,
        max_recovery_charge: 512 * 1024 * 1024,
    };

    pub(crate) fn check_file_len(self, len: u64) -> io::Result<()> {
        if len > self.max_journal_bytes {
            return Err(invalid_data("v2 journal exceeds the configured size limit"));
        }
        Ok(())
    }

    pub(crate) fn live_charge(self, count: usize, payload_bytes: usize) -> Option<usize> {
        payload_bytes.checked_add(count.checked_mul(256)?)
    }

    pub(crate) fn check_live(self, count: usize, payload_bytes: usize) -> io::Result<usize> {
        if count > self.max_live_records || payload_bytes > self.max_live_payload_bytes {
            return Err(invalid_data("v2 live-state limit exceeded"));
        }
        let charge = self
            .live_charge(count, payload_bytes)
            .ok_or_else(|| invalid_data("v2 recovery charge overflow"))?;
        if charge > self.max_recovery_charge {
            return Err(invalid_data("v2 recovery charge limit exceeded"));
        }
        Ok(charge)
    }

    /// Worst-case simultaneous frame, plaintext, decoded-operation and
    /// operation-node estimate, checked before frame-sized allocations.
    pub(crate) fn check_frame_allocation(
        self,
        live_charge: usize,
        ciphertext_len: usize,
    ) -> io::Result<()> {
        let frame_charge = ciphertext_len
            .checked_mul(3)
            .and_then(|n| n.checked_add(MAX_OPERATIONS.checked_mul(384)?))
            .ok_or_else(|| invalid_data("v2 recovery charge overflow"))?;
        if live_charge
            .checked_add(frame_charge)
            .is_none_or(|charge| charge > self.max_recovery_charge)
        {
            return Err(invalid_data("v2 recovery charge limit exceeded"));
        }
        Ok(())
    }

    pub(crate) fn check_recovery_transition(
        self,
        old_live_charge: usize,
        ciphertext_len: usize,
        operation_bytes: usize,
        operation_count: usize,
        new_count: usize,
        new_payload_bytes: usize,
    ) -> io::Result<()> {
        let new_charge = self.check_live(new_count, new_payload_bytes)?;
        let operations_charge = operation_bytes
            .checked_mul(2)
            .and_then(|n| n.checked_add(operation_count.checked_mul(384)?))
            .ok_or_else(|| invalid_data("v2 recovery charge overflow"))?;
        let total = old_live_charge
            .checked_add(ciphertext_len)
            .and_then(|n| n.checked_add(operations_charge))
            .and_then(|n| n.checked_add(new_charge))
            .ok_or_else(|| invalid_data("v2 recovery charge overflow"))?;
        if total > self.max_recovery_charge {
            return Err(invalid_data("v2 recovery charge limit exceeded"));
        }
        Ok(())
    }

    pub(crate) fn check_commit_charge(
        self,
        old_live_charge: usize,
        frame_len: usize,
        delta_charge: usize,
        staged_key_charge: usize,
    ) -> io::Result<()> {
        let total = old_live_charge
            .checked_add(frame_len)
            .and_then(|n| n.checked_add(delta_charge))
            .and_then(|n| n.checked_add(staged_key_charge))
            .ok_or_else(|| invalid_input("v2 recovery charge overflow"))?;
        if total > self.max_recovery_charge {
            return Err(invalid_input(
                "v2 transaction recovery charge limit exceeded",
            ));
        }
        Ok(())
    }

    pub(crate) fn minimum_file_len(self) -> io::Result<()> {
        if self.max_journal_bytes < HEADER_LEN as u64 {
            return Err(invalid_input("journal limit is smaller than the v2 header"));
        }
        Ok(())
    }
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
