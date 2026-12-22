use super::ast::Statement;
use super::parser::ParseError;
use crate::storage::{MAX_KEY_LEN, MAX_VALUE_LEN};

pub(super) fn validate(statement: &Statement) -> Result<(), ParseError> {
    let (key, value, key_position, value_position) = match statement {
        Statement::Put {
            key,
            value,
            key_position,
            value_position,
        } => (
            key.as_slice(),
            Some(value.as_slice()),
            *key_position,
            *value_position,
        ),
        Statement::Get { key, key_position } | Statement::Delete { key, key_position } => {
            (key.as_slice(), None, *key_position, 0)
        }
        Statement::ScanPrefix {
            prefix,
            prefix_position,
        } => {
            if prefix.len() > MAX_KEY_LEN {
                return Err(ParseError::new(
                    *prefix_position,
                    "prefix exceeds the supported size",
                ));
            }
            return Ok(());
        }
    };
    if key.is_empty() {
        return Err(ParseError::new(key_position, "key cannot be empty"));
    }
    if key.len() > MAX_KEY_LEN {
        return Err(ParseError::new(
            key_position,
            "key exceeds the supported size",
        ));
    }
    if value.is_some_and(|value| value.len() > MAX_VALUE_LEN) {
        return Err(ParseError::new(
            value_position,
            "value exceeds the supported size",
        ));
    }
    Ok(())
}
