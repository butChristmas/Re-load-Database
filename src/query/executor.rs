use crate::engine::{Database, Mutation};
use crate::storage::{MAX_KEY_LEN, MAX_VALUE_LEN};

use super::ast::{QueryResult, Statement};
use super::parser::{parse, parse_batch};
use super::QueryError;

const MAX_SCAN_ROWS: usize = 1000;
const MAX_SCAN_BYTES: usize = MAX_VALUE_LEN + MAX_KEY_LEN;

/// Parses and executes one query.
///
/// The grammar supports `PUT "key" "value"`, `GET "key"`, `DELETE "key"`,
/// and `SCAN PREFIX "prefix"`. Literals accept `\"`, `\\`, `\n`, `\r`, `\t`,
/// and `\0`. Queries cannot access files or invoke programs. Use
/// [`execute_batch`] for a mutation-only semicolon-separated batch.
pub fn execute(database: &mut Database, query: &str) -> Result<QueryResult, QueryError> {
    let statement = parse(query).map_err(QueryError::Parse)?;
    execute_statement(database, statement)
}

/// Parses and executes a mutation-only batch atomically.
///
/// Read statements and mixed read/mutation batches are rejected because this
/// API has no read transaction or snapshot model yet.
pub fn execute_batch(database: &mut Database, query: &str) -> Result<QueryResult, QueryError> {
    let statements = parse_batch(query).map_err(QueryError::Parse)?;
    let mut mutations = Vec::with_capacity(statements.len());
    for statement in statements {
        match statement {
            Statement::Put { key, value, .. } => mutations.push(Mutation::Put { key, value }),
            Statement::Delete { key, .. } => mutations.push(Mutation::Delete { key }),
            Statement::Get { .. } | Statement::ScanPrefix { .. } => {
                return Err(QueryError::ResourceLimit(
                    "mutation batches cannot contain read statements",
                ));
            }
        }
    }
    if mutations.is_empty() {
        return Err(QueryError::ResourceLimit("mutation batch is empty"));
    }
    database
        .write_batch(mutations)
        .map(|()| QueryResult::Applied)
        .map_err(QueryError::Storage)
}

fn execute_statement(
    database: &mut Database,
    statement: Statement,
) -> Result<QueryResult, QueryError> {
    match statement {
        Statement::Put { key, value, .. } => database
            .put(&key, &value)
            .map(|()| QueryResult::Applied)
            .map_err(QueryError::Storage),
        Statement::Get { key, .. } => Ok(QueryResult::Value(
            database.get(&key).map(|value| value.to_vec()),
        )),
        Statement::Delete { key, .. } => database
            .delete(&key)
            .map(|()| QueryResult::Applied)
            .map_err(QueryError::Storage),
        Statement::ScanPrefix { prefix, .. } => {
            let mut rows = Vec::new();
            let mut raw_bytes = 0usize;

            for (key, value) in database.scan_prefix(&prefix) {
                if rows.len() >= MAX_SCAN_ROWS {
                    return Err(QueryError::ResourceLimit(
                        "SCAN exceeds the supported row count",
                    ));
                }

                let row_bytes =
                    key.len()
                        .checked_add(value.len())
                        .ok_or(QueryError::ResourceLimit(
                            "SCAN exceeds the supported byte count",
                        ))?;
                let Some(next_raw_bytes) = raw_bytes.checked_add(row_bytes) else {
                    return Err(QueryError::ResourceLimit(
                        "SCAN exceeds the supported byte count",
                    ));
                };
                if next_raw_bytes > MAX_SCAN_BYTES {
                    return Err(QueryError::ResourceLimit(
                        "SCAN exceeds the supported byte count",
                    ));
                }

                raw_bytes = next_raw_bytes;
                rows.push((key.to_vec(), value.to_vec()));
            }

            Ok(QueryResult::Rows(rows))
        }
    }
}
