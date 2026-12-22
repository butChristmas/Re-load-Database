use std::collections::BTreeMap;

use crate::storage::Operation;

#[derive(Eq, PartialEq)]
pub(crate) struct IndexManager {
    records: BTreeMap<Vec<u8>, Option<Vec<u8>>>,
    live_count: usize,
    payload_bytes: usize,
}

pub(crate) struct PreparedDelta {
    changes: BTreeMap<Vec<u8>, Option<Vec<u8>>>,
    live_count: usize,
    payload_bytes: usize,
}

impl IndexManager {
    pub(crate) fn new() -> Self {
        Self {
            records: BTreeMap::new(),
            live_count: 0,
            payload_bytes: 0,
        }
    }

    pub(crate) fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.records.get(key).and_then(Option::as_deref)
    }

    pub(crate) fn scan_prefix<'a>(
        &'a self,
        prefix: &[u8],
    ) -> impl Iterator<Item = (&'a [u8], &'a [u8])> + 'a {
        let prefix = prefix.to_vec();
        self.records
            .range(prefix.clone()..)
            .take_while(move |(key, _)| key.starts_with(&prefix))
            .filter_map(|(key, value)| value.as_deref().map(|value| (key.as_slice(), value)))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&[u8], &[u8])> {
        self.records
            .iter()
            .filter_map(|(key, value)| value.as_deref().map(|value| (key.as_slice(), value)))
    }

    pub(crate) fn prepare(&self, operations: Vec<Operation>) -> Option<PreparedDelta> {
        let mut changes = BTreeMap::new();
        for operation in operations {
            match operation {
                Operation::Put { key, value } => {
                    changes.insert(key, Some(value));
                }
                Operation::Delete { key } => {
                    changes.insert(key, None);
                }
            }
        }

        let mut live_count = self.live_count;
        let mut payload_bytes = self.payload_bytes;
        for (key, value) in &changes {
            if let Some(old_value) = self.get(key) {
                live_count = live_count.checked_sub(1)?;
                let old_bytes = key.len().checked_add(old_value.len())?;
                payload_bytes = payload_bytes.checked_sub(old_bytes)?;
            }
            if let Some(new_value) = value {
                live_count = live_count.checked_add(1)?;
                let new_bytes = key.len().checked_add(new_value.len())?;
                payload_bytes = payload_bytes.checked_add(new_bytes)?;
            }
        }
        Some(PreparedDelta {
            changes,
            live_count,
            payload_bytes,
        })
    }

    /// Inserts invisible placeholders before durable I/O so publication never
    /// needs to allocate a B-tree node after the journal sync.
    pub(crate) fn stage(&mut self, prepared: &PreparedDelta) {
        for key in prepared.changes.keys() {
            self.records.entry(key.clone()).or_insert(None);
        }
    }

    pub(crate) fn discard_staged(&mut self, prepared: &PreparedDelta) {
        for key in prepared.changes.keys() {
            if self.records.get(key).is_some_and(Option::is_none) {
                self.records.remove(key);
            }
        }
    }

    /// Publishes a staged delta without allocating after the durable sync.
    pub(crate) fn publish(&mut self, prepared: PreparedDelta) {
        for (key, value) in prepared.changes {
            match value {
                Some(value) => {
                    *self.records.get_mut(&key).expect("prepared key was staged") = Some(value);
                }
                None => {
                    self.records.remove(&key);
                }
            }
        }
        self.live_count = prepared.live_count;
        self.payload_bytes = prepared.payload_bytes;
    }

    pub(crate) fn stats(&self) -> (usize, usize) {
        (self.live_count, self.payload_bytes)
    }

    pub(crate) fn len(&self) -> usize {
        self.live_count
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.live_count == 0
    }
}

impl PreparedDelta {
    pub(crate) fn stats(&self) -> (usize, usize) {
        (self.live_count, self.payload_bytes)
    }

    pub(crate) fn delta_charge(&self) -> Option<usize> {
        let payload = self
            .changes
            .iter()
            .try_fold(0usize, |total, (key, value)| {
                total
                    .checked_add(key.len())?
                    .checked_add(value.as_ref().map_or(0, Vec::len))
            })?;
        payload.checked_add(self.changes.len().checked_mul(256)?)
    }

    pub(crate) fn staged_key_charge(&self) -> Option<usize> {
        let keys = self
            .changes
            .keys()
            .try_fold(0usize, |total, key| total.checked_add(key.len()))?;
        keys.checked_add(self.changes.len().checked_mul(256)?)
    }
}
