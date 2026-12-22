use std::io;

use zeroize::Zeroizing;

use super::format::{MAX_FRAME_LEN, MAX_KEY_LEN, MAX_OPERATIONS, MAX_VALUE_LEN};

#[derive(Debug)]
pub(crate) enum Operation {
    Put { key: Vec<u8>, value: Vec<u8> },
    Delete { key: Vec<u8> },
}

pub(crate) fn validate_operations(operations: &[Operation]) -> io::Result<()> {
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

pub(crate) fn encode_transaction(
    sequence: u64,
    operations: &[Operation],
) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut body = Zeroizing::new(Vec::new());
    body.extend_from_slice(&sequence.to_le_bytes());
    body.extend_from_slice(&(operations.len() as u32).to_le_bytes());
    for operation in operations {
        let operation_len = match operation {
            Operation::Put { key, value } => 1 + 4 + 4 + key.len() + value.len(),
            Operation::Delete { key } => 1 + 4 + key.len(),
        };
        let new_body_len = body
            .len()
            .checked_add(operation_len)
            .ok_or_else(|| invalid_input("transaction exceeds the maximum supported size"))?;
        if new_body_len > MAX_FRAME_LEN {
            return Err(invalid_input(
                "transaction exceeds the maximum supported size",
            ));
        }

        match operation {
            Operation::Put { key, value } => {
                body.push(1);
                body.extend_from_slice(&(key.len() as u32).to_le_bytes());
                body.extend_from_slice(&(value.len() as u32).to_le_bytes());
                body.extend_from_slice(key);
                body.extend_from_slice(value);
            }
            Operation::Delete { key } => {
                body.push(2);
                body.extend_from_slice(&(key.len() as u32).to_le_bytes());
                body.extend_from_slice(key);
            }
        }
    }
    Ok(body)
}

pub(crate) fn decode_transaction(body: &[u8]) -> io::Result<(u64, Vec<Operation>)> {
    let mut cursor = 0;
    let sequence = take_u64(body, &mut cursor)?;
    let operation_count = take_u32(body, &mut cursor)? as usize;
    if operation_count == 0 {
        return Err(invalid_data("transaction must contain an operation"));
    }
    if operation_count > MAX_OPERATIONS {
        return Err(invalid_data("too many operations in transaction"));
    }

    let mut operations = Vec::with_capacity(operation_count.min(1024));
    for _ in 0..operation_count {
        let tag = take_u8(body, &mut cursor)?;
        let key_len = take_u32(body, &mut cursor)? as usize;
        if key_len == 0 || key_len > MAX_KEY_LEN {
            return Err(invalid_data("invalid key length in transaction"));
        }
        match tag {
            1 => {
                let value_len = take_u32(body, &mut cursor)? as usize;
                if value_len > MAX_VALUE_LEN {
                    return Err(invalid_data("invalid value length in transaction"));
                }
                let key = take_bytes(body, &mut cursor, key_len)?.to_vec();
                let value = take_bytes(body, &mut cursor, value_len)?.to_vec();
                operations.push(Operation::Put { key, value });
            }
            2 => {
                let key = take_bytes(body, &mut cursor, key_len)?.to_vec();
                operations.push(Operation::Delete { key });
            }
            _ => return Err(invalid_data("unknown operation in transaction")),
        }
    }
    if cursor != body.len() {
        return Err(invalid_data("unexpected trailing data in transaction"));
    }
    Ok((sequence, operations))
}

fn take_u8(input: &[u8], cursor: &mut usize) -> io::Result<u8> {
    let value = *input
        .get(*cursor)
        .ok_or_else(|| invalid_data("truncated transaction"))?;
    *cursor += 1;
    Ok(value)
}

fn take_u32(input: &[u8], cursor: &mut usize) -> io::Result<u32> {
    let bytes = take_bytes(input, cursor, 4)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn take_u64(input: &[u8], cursor: &mut usize) -> io::Result<u64> {
    let bytes = take_bytes(input, cursor, 8)?;
    Ok(u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn take_bytes<'a>(input: &'a [u8], cursor: &mut usize, len: usize) -> io::Result<&'a [u8]> {
    let end = cursor
        .checked_add(len)
        .ok_or_else(|| invalid_data("transaction length overflow"))?;
    let bytes = input
        .get(*cursor..end)
        .ok_or_else(|| invalid_data("truncated transaction"))?;
    *cursor = end;
    Ok(bytes)
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
