use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;

use super::pages::{Page, HEADER_SIZE, MAX_RECORD_SIZE, PAGE_SIZE, SLOT_SIZE};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct RecordId(u64);

pub(crate) enum RecordMutation {
    Insert(Vec<u8>),
    Replace { id: RecordId, bytes: Vec<u8> },
    Delete { id: RecordId },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Locator {
    physical_slot: usize,
    page_id: u64,
    generation: u64,
}

#[derive(Clone)]
struct PhysicalSlot {
    generation: u64,
    page: Option<Page>,
}

pub(crate) struct PageManager {
    slots: Vec<PhysicalSlot>,
    locators: HashMap<RecordId, Locator>,
    next_record_id: u64,
    next_page_id: u64,
}

impl PageManager {
    pub(crate) fn new() -> Self {
        Self {
            slots: Vec::new(),
            locators: HashMap::new(),
            next_record_id: 1,
            next_page_id: 1,
        }
    }

    pub(crate) fn apply_batch(&mut self, changes: &[RecordMutation]) -> io::Result<Vec<RecordId>> {
        self.verify()?;

        let mut staged_slots = self.slots.clone();
        let mut staged_locators = self.locators.clone();
        let mut next_record_id = self.next_record_id;
        let mut next_page_id = self.next_page_id;
        let mut inserted_ids = Vec::new();

        for change in changes {
            match change {
                RecordMutation::Insert(bytes) => {
                    validate_record(bytes)?;
                    let following_id = next_record_id
                        .checked_add(1)
                        .ok_or_else(|| invalid_data("record ID space exhausted"))?;
                    let id = RecordId(next_record_id);
                    place_record(
                        &mut staged_slots,
                        &mut staged_locators,
                        &mut next_page_id,
                        id,
                        bytes,
                    )?;
                    next_record_id = following_id;
                    inserted_ids.push(id);
                }
                RecordMutation::Replace { id, bytes } => {
                    validate_record(bytes)?;
                    let locator = *staged_locators
                        .get(id)
                        .ok_or_else(|| not_found("record ID does not exist"))?;
                    let current_page = checked_page(&staged_slots, *id, locator)?;
                    let mut records = current_page.records()?;
                    if records.remove(&id.0).is_none() {
                        return Err(invalid_data("record locator does not match page slot"));
                    }

                    let mut replaced_records = records.clone();
                    replaced_records.insert(id.0, bytes.clone());
                    if map_fits(&replaced_records)? {
                        let page_id = current_page.page_id();
                        let generation = current_page.generation();
                        staged_slots[locator.physical_slot].page =
                            Some(Page::with_records(page_id, generation, &replaced_records)?);
                    } else {
                        if records.is_empty() {
                            staged_slots[locator.physical_slot].page = None;
                        } else {
                            staged_slots[locator.physical_slot].page = Some(Page::with_records(
                                current_page.page_id(),
                                current_page.generation(),
                                &records,
                            )?);
                        }
                        staged_locators.remove(id);
                        place_record(
                            &mut staged_slots,
                            &mut staged_locators,
                            &mut next_page_id,
                            *id,
                            bytes,
                        )?;
                    }
                }
                RecordMutation::Delete { id } => {
                    let locator = *staged_locators
                        .get(id)
                        .ok_or_else(|| not_found("record ID does not exist"))?;
                    let page = checked_page(&staged_slots, *id, locator)?;
                    let mut records = page.records()?;
                    if records.remove(&id.0).is_none() {
                        return Err(invalid_data("record locator does not match page slot"));
                    }
                    if records.is_empty() {
                        staged_slots[locator.physical_slot].page = None;
                    } else {
                        staged_slots[locator.physical_slot].page = Some(Page::with_records(
                            page.page_id(),
                            page.generation(),
                            &records,
                        )?);
                    }
                    staged_locators.remove(id);
                }
            }
        }

        verify_state(
            &staged_slots,
            &staged_locators,
            next_record_id,
            next_page_id,
        )?;

        self.slots = staged_slots;
        self.locators = staged_locators;
        self.next_record_id = next_record_id;
        self.next_page_id = next_page_id;
        Ok(inserted_ids)
    }

    pub(crate) fn read(&self, id: RecordId) -> io::Result<&[u8]> {
        let locator = *self
            .locators
            .get(&id)
            .ok_or_else(|| not_found("record ID does not exist"))?;
        let page = checked_page(&self.slots, id, locator)?;
        page.record(id.0)?
            .ok_or_else(|| invalid_data("record locator does not match page slot"))
    }

    pub(crate) fn verify(&self) -> io::Result<()> {
        verify_state(
            &self.slots,
            &self.locators,
            self.next_record_id,
            self.next_page_id,
        )
    }
}

fn place_record(
    slots: &mut Vec<PhysicalSlot>,
    locators: &mut HashMap<RecordId, Locator>,
    next_page_id: &mut u64,
    id: RecordId,
    bytes: &[u8],
) -> io::Result<()> {
    validate_record(bytes)?;
    if id.0 == 0 || locators.contains_key(&id) {
        return Err(invalid_data("duplicate or zero record ID"));
    }

    for (physical_slot, slot) in slots.iter_mut().enumerate() {
        let Some(page) = slot.page.as_ref() else {
            continue;
        };
        let mut records = page.records()?;
        if records.contains_key(&id.0) {
            return Err(invalid_data("duplicate record ID in page"));
        }
        records.insert(id.0, bytes.to_vec());
        if !map_fits(&records)? {
            records.remove(&id.0);
            continue;
        }
        let page_id = page.page_id();
        let generation = page.generation();
        slot.page = Some(Page::with_records(page_id, generation, &records)?);
        locators.insert(
            id,
            Locator {
                physical_slot,
                page_id,
                generation,
            },
        );
        return Ok(());
    }

    let following_page_id = next_page_id
        .checked_add(1)
        .ok_or_else(|| invalid_data("page ID space exhausted"))?;
    let physical_slot = slots
        .iter()
        .position(|slot| slot.page.is_none())
        .unwrap_or(slots.len());
    let generation = if physical_slot == slots.len() {
        1
    } else {
        slots[physical_slot]
            .generation
            .checked_add(1)
            .ok_or_else(|| invalid_data("page generation space exhausted"))?
    };
    let page_id = *next_page_id;
    let mut records = BTreeMap::new();
    records.insert(id.0, bytes.to_vec());
    let page = Page::with_records(page_id, generation, &records)?;

    if physical_slot == slots.len() {
        slots.push(PhysicalSlot {
            generation,
            page: Some(page),
        });
    } else {
        slots[physical_slot].generation = generation;
        slots[physical_slot].page = Some(page);
    }
    *next_page_id = following_page_id;
    locators.insert(
        id,
        Locator {
            physical_slot,
            page_id,
            generation,
        },
    );
    Ok(())
}

fn checked_page(slots: &[PhysicalSlot], id: RecordId, locator: Locator) -> io::Result<&Page> {
    let slot = slots
        .get(locator.physical_slot)
        .ok_or_else(|| invalid_data("record locator physical slot is invalid"))?;
    let page = slot
        .page
        .as_ref()
        .ok_or_else(|| invalid_data("record locator references a free page"))?;
    if slot.generation != locator.generation
        || page.generation() != locator.generation
        || page.page_id() != locator.page_id
        || page.record(id.0)?.is_none()
    {
        return Err(invalid_data("record locator does not match current page"));
    }
    Ok(page)
}

fn verify_state(
    slots: &[PhysicalSlot],
    locators: &HashMap<RecordId, Locator>,
    next_record_id: u64,
    next_page_id: u64,
) -> io::Result<()> {
    if next_record_id == 0 || next_page_id == 0 {
        return Err(invalid_data("allocation counters must be nonzero"));
    }

    let mut page_ids = HashSet::new();
    let mut record_ids = HashSet::new();
    for (physical_slot, slot) in slots.iter().enumerate() {
        match slot.page.as_ref() {
            Some(page) => {
                page.verify()?;
                if slot.generation == 0 || page.generation() != slot.generation {
                    return Err(invalid_data("page generation disagrees with physical slot"));
                }
                if page.page_id() >= next_page_id || !page_ids.insert(page.page_id()) {
                    return Err(invalid_data("duplicate or invalid logical page ID"));
                }
                let page_records = page.records()?;
                for record_id in page_records.keys() {
                    let id = RecordId(*record_id);
                    if *record_id >= next_record_id || !record_ids.insert(id) {
                        return Err(invalid_data("duplicate or invalid live record ID"));
                    }
                    let expected = Locator {
                        physical_slot,
                        page_id: page.page_id(),
                        generation: page.generation(),
                    };
                    if locators.get(&id) != Some(&expected) {
                        return Err(invalid_data("page slot has no matching record locator"));
                    }
                }
            }
            None if slot.generation == 0 => {
                return Err(invalid_data("physical page slot was never allocated"));
            }
            None => {}
        }
    }

    if record_ids.len() != locators.len() {
        return Err(invalid_data(
            "record locator count disagrees with page slots",
        ));
    }
    for (&id, &locator) in locators {
        if !record_ids.contains(&id) {
            return Err(invalid_data("record locator references an unknown record"));
        }
        checked_page(slots, id, locator)?;
    }
    Ok(())
}

fn map_fits(records: &BTreeMap<u64, Vec<u8>>) -> io::Result<bool> {
    let directory_size = SLOT_SIZE
        .checked_mul(records.len())
        .and_then(|size| HEADER_SIZE.checked_add(size))
        .ok_or_else(|| invalid_data("slot directory size overflows"))?;
    let payload_size = records.values().try_fold(0usize, |total, record| {
        validate_record(record)?;
        total
            .checked_add(record.len())
            .ok_or_else(|| invalid_data("page payload size overflows"))
    })?;
    Ok(directory_size
        .checked_add(payload_size)
        .is_some_and(|size| size <= PAGE_SIZE))
}

fn validate_record(bytes: &[u8]) -> io::Result<()> {
    if bytes.is_empty() || bytes.len() > MAX_RECORD_SIZE {
        return Err(invalid_input(
            "record length is outside the supported range",
        ));
    }
    Ok(())
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn not_found(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, message)
}

#[cfg(test)]
#[path = "page_manager_tests.rs"]
mod tests;
