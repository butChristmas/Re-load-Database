use std::collections::BTreeMap;
use std::io;

use super::super::pages::Page;
use super::{PageManager, RecordId, RecordMutation};

fn invalid_input(error: io::Error) {
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn insert_returns_monotonic_ids_and_reads_stored_bytes() {
    let mut manager = PageManager::new();
    let ids = manager
        .apply_batch(&[
            RecordMutation::Insert(b"alpha".to_vec()),
            RecordMutation::Insert(b"beta".to_vec()),
        ])
        .unwrap();
    assert_eq!(ids, vec![RecordId(1), RecordId(2)]);
    assert_eq!(manager.read(RecordId(1)).unwrap(), b"alpha");
    assert_eq!(manager.read(RecordId(2)).unwrap(), b"beta");
    manager.verify().unwrap();
}

#[test]
fn empty_maximum_and_oversized_records_follow_size_contract() {
    let mut manager = PageManager::new();
    invalid_input(
        manager
            .apply_batch(&[RecordMutation::Insert(Vec::new())])
            .unwrap_err(),
    );
    invalid_input(
        manager
            .apply_batch(&[RecordMutation::Insert(vec![0xa5; 4021])])
            .unwrap_err(),
    );

    let id = manager
        .apply_batch(&[RecordMutation::Insert(vec![0x5a; 4020])])
        .unwrap()[0];
    assert_eq!(manager.read(id).unwrap().len(), 4020);
}

#[test]
fn replacement_delete_and_unknown_reads_are_distinct() {
    let mut manager = PageManager::new();
    let id = manager
        .apply_batch(&[RecordMutation::Insert(b"old".to_vec())])
        .unwrap()[0];
    manager
        .apply_batch(&[RecordMutation::Replace {
            id,
            bytes: b"new value".to_vec(),
        }])
        .unwrap();
    assert_eq!(manager.read(id).unwrap(), b"new value");

    manager
        .apply_batch(&[RecordMutation::Delete { id }])
        .unwrap();
    let error = manager.read(id).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let error = manager
        .apply_batch(&[RecordMutation::Replace {
            id,
            bytes: b"stale".to_vec(),
        }])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn stale_id_is_never_reused_after_delete_or_page_slot_reuse() {
    let mut manager = PageManager::new();
    let first = manager
        .apply_batch(&[RecordMutation::Insert(b"first".to_vec())])
        .unwrap()[0];
    let old_locator = *manager.locators.get(&first).unwrap();
    let old_slot = manager.slots[old_locator.physical_slot].clone();
    let old_page_id = old_slot.page.as_ref().unwrap().page_id();
    let old_generation = old_slot.generation;
    manager
        .apply_batch(&[RecordMutation::Delete { id: first }])
        .unwrap();
    let second = manager
        .apply_batch(&[RecordMutation::Insert(b"second".to_vec())])
        .unwrap()[0];
    assert_ne!(first, second);
    assert_eq!(first.0 + 1, second.0);
    assert_eq!(
        manager.slots[old_locator.physical_slot]
            .page
            .as_ref()
            .unwrap()
            .page_id(),
        old_page_id + 1
    );
    assert_eq!(
        manager.slots[old_locator.physical_slot].generation,
        old_generation + 1
    );
    match super::checked_page(&manager.slots, first, old_locator) {
        Ok(_) => panic!("stale locator unexpectedly resolved"),
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::InvalidData),
    }
    assert_eq!(
        manager.read(first).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn batch_operations_are_applied_in_order_and_insert_ids_match_order() {
    let mut manager = PageManager::new();
    let first = manager
        .apply_batch(&[
            RecordMutation::Insert(b"a".to_vec()),
            RecordMutation::Insert(b"b".to_vec()),
        ])
        .unwrap();
    let third = manager
        .apply_batch(&[
            RecordMutation::Replace {
                id: first[0],
                bytes: b"aa".to_vec(),
            },
            RecordMutation::Delete { id: first[1] },
            RecordMutation::Insert(b"c".to_vec()),
            RecordMutation::Replace {
                id: RecordId(first[0].0),
                bytes: b"aaa".to_vec(),
            },
        ])
        .unwrap();
    assert_eq!(third, vec![RecordId(3)]);
    assert_eq!(manager.read(RecordId(1)).unwrap(), b"aaa");
    assert_eq!(
        manager.read(RecordId(2)).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(manager.read(RecordId(3)).unwrap(), b"c");
    manager.verify().unwrap();
}

#[test]
fn failed_batch_rolls_back_records_pages_and_allocated_ids() {
    let mut manager = PageManager::new();
    let original = manager
        .apply_batch(&[RecordMutation::Insert(b"preserve".to_vec())])
        .unwrap()[0];

    let error = manager
        .apply_batch(&[
            RecordMutation::Insert(b"new".to_vec()),
            RecordMutation::Delete { id: RecordId(999) },
        ])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);

    assert_eq!(manager.read(original).unwrap(), b"preserve");
    assert_eq!(
        manager.read(RecordId(2)).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    manager.verify().unwrap();
}

#[test]
fn delete_followed_by_replace_in_same_batch_rolls_back_entire_batch() {
    let mut manager = PageManager::new();
    let id = manager
        .apply_batch(&[RecordMutation::Insert(b"keep".to_vec())])
        .unwrap()[0];
    let error = manager
        .apply_batch(&[
            RecordMutation::Insert(b"allocated-only-on-success".to_vec()),
            RecordMutation::Delete { id },
            RecordMutation::Replace {
                id,
                bytes: b"invalid".to_vec(),
            },
        ])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(manager.read(id).unwrap(), b"keep");
    assert_eq!(
        manager.read(RecordId(2)).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    manager.verify().unwrap();
}

#[test]
fn replacement_that_no_longer_fits_moves_to_a_different_page() {
    let mut manager = PageManager::new();
    let ids = manager
        .apply_batch(&[
            RecordMutation::Insert(vec![0x11; 2000]),
            RecordMutation::Insert(vec![0x22; 2000]),
        ])
        .unwrap();

    let old_first_locator = *manager.locators.get(&ids[0]).unwrap();
    manager
        .apply_batch(&[RecordMutation::Replace {
            id: ids[0],
            bytes: vec![0x33; 4020],
        }])
        .unwrap();

    let new_first_locator = *manager.locators.get(&ids[0]).unwrap();
    let second_locator = *manager.locators.get(&ids[1]).unwrap();
    assert_ne!(
        old_first_locator.physical_slot,
        new_first_locator.physical_slot
    );
    assert_ne!(old_first_locator.page_id, new_first_locator.page_id);
    assert_eq!(
        second_locator.physical_slot,
        old_first_locator.physical_slot
    );
    assert_eq!(manager.read(ids[0]).unwrap(), &vec![0x33; 4020][..]);
    assert_eq!(manager.read(ids[1]).unwrap(), &vec![0x22; 2000][..]);
    manager.verify().unwrap();
}

#[test]
fn failed_batch_after_replacement_preserves_state_counters_and_generations() {
    let mut manager = PageManager::new();
    let ids = manager
        .apply_batch(&[
            RecordMutation::Insert(vec![0x41; 2000]),
            RecordMutation::Insert(vec![0x42; 2000]),
        ])
        .unwrap();
    manager
        .apply_batch(&[RecordMutation::Replace {
            id: ids[0],
            bytes: vec![0x43; 4020],
        }])
        .unwrap();

    let snapshot_slots = manager.slots.clone();
    let snapshot_locators = manager.locators.clone();
    let snapshot_next_record_id = manager.next_record_id;
    let snapshot_next_page_id = manager.next_page_id;

    let error = manager
        .apply_batch(&[
            RecordMutation::Replace {
                id: ids[0],
                bytes: vec![0x44; 3900],
            },
            RecordMutation::Insert(vec![0x45; 100]),
            RecordMutation::Delete { id: RecordId(999) },
        ])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);

    assert_eq!(manager.next_record_id, snapshot_next_record_id);
    assert_eq!(manager.next_page_id, snapshot_next_page_id);
    assert_eq!(manager.locators, snapshot_locators);
    assert_eq!(manager.slots.len(), snapshot_slots.len());
    for (index, slot) in manager.slots.iter().enumerate() {
        assert_eq!(slot.generation, snapshot_slots[index].generation);
        match (&slot.page, &snapshot_slots[index].page) {
            (Some(page), Some(snapshot)) => {
                assert_eq!(page.as_bytes(), snapshot.as_bytes());
            }
            (None, None) => {}
            _ => panic!("page presence changed after failed batch"),
        }
    }
    assert_eq!(manager.read(ids[0]).unwrap(), &vec![0x43; 4020][..]);
    assert_eq!(manager.read(ids[1]).unwrap(), &vec![0x42; 2000][..]);
    assert_eq!(
        manager
            .read(RecordId(snapshot_next_record_id))
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotFound
    );
    manager.verify().unwrap();
}

#[test]
fn verify_rejects_zero_and_corrupt_allocation_counters() {
    let mut zero_record = PageManager::new();
    zero_record.next_record_id = 0;
    assert_eq!(
        zero_record.verify().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );

    let mut zero_page = PageManager::new();
    zero_page.next_page_id = 0;
    assert_eq!(
        zero_page.verify().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );

    let mut live_record = PageManager::new();
    live_record
        .apply_batch(&[RecordMutation::Insert(b"record".to_vec())])
        .unwrap();
    live_record.next_record_id = 1;
    assert_eq!(
        live_record.verify().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );

    let mut live_page = PageManager::new();
    live_page
        .apply_batch(&[RecordMutation::Insert(b"page".to_vec())])
        .unwrap();
    live_page.next_page_id = 1;
    assert_eq!(
        live_page.verify().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn allocation_exhaustion_rejects_before_publishing_state() {
    let mut manager = PageManager::new();
    manager.next_record_id = u64::MAX;
    let error = manager
        .apply_batch(&[RecordMutation::Insert(b"exhausted".to_vec())])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(manager.locators.len(), 0);
    assert!(manager.slots.is_empty());
    manager.verify().unwrap();
}

#[test]
fn page_id_exhaustion_rejects_before_publishing_state() {
    let mut manager = PageManager::new();
    manager.next_page_id = u64::MAX;
    let error = manager
        .apply_batch(&[RecordMutation::Insert(b"page-exhausted".to_vec())])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(manager.locators.len(), 0);
    assert!(manager.slots.is_empty());
    manager.verify().unwrap();
}

#[test]
fn page_generation_exhaustion_rejects_slot_reuse() {
    let mut manager = PageManager::new();
    let id = manager
        .apply_batch(&[RecordMutation::Insert(b"reuse".to_vec())])
        .unwrap()[0];
    manager
        .apply_batch(&[RecordMutation::Delete { id }])
        .unwrap();
    manager.slots[0].generation = u64::MAX;

    let error = manager
        .apply_batch(&[RecordMutation::Insert(b"new-generation".to_vec())])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(manager.locators.len(), 0);
    manager.verify().unwrap();
}

#[test]
fn verify_rejects_duplicate_page_ids_and_invalid_locator_state() {
    let mut manager = PageManager::new();
    let ids = manager
        .apply_batch(&[
            RecordMutation::Insert(b"one".to_vec()),
            RecordMutation::Insert(b"two".to_vec()),
            RecordMutation::Insert(b"three".to_vec()),
        ])
        .unwrap();

    assert!(manager.verify().is_ok());
    let mut records = BTreeMap::new();
    records.insert(ids[2].0, b"three".to_vec());
    let duplicate = Page::with_records(1, 1, &records).unwrap();
    if let Some(slot) = manager.slots.iter_mut().find(|slot| slot.page.is_some()) {
        slot.page = Some(duplicate);
    }
    assert_eq!(
        manager.verify().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );

    let mut restored = PageManager::new();
    let id = restored
        .apply_batch(&[RecordMutation::Insert(b"locator".to_vec())])
        .unwrap()[0];
    let mut wrong_locator = *restored.locators.get(&id).unwrap();
    wrong_locator.page_id ^= 1;
    restored.locators.insert(id, wrong_locator);
    assert_eq!(
        restored.verify().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn free_page_slot_is_reused_for_later_records() {
    let mut manager = PageManager::new();
    let id = manager
        .apply_batch(&[RecordMutation::Insert(vec![7; 100])])
        .unwrap()[0];
    manager
        .apply_batch(&[RecordMutation::Delete { id }])
        .unwrap();
    let replacement = manager
        .apply_batch(&[RecordMutation::Insert(vec![9; 50])])
        .unwrap()[0];
    assert_ne!(id, replacement);
    assert_eq!(manager.read(replacement).unwrap(), &vec![9; 50][..]);
    manager.verify().unwrap();
}
