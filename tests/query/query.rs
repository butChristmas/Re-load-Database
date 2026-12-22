use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use re_load_database::query::{self, QueryError, QueryResult};
use re_load_database::{Database, Mutation};

static NEXT_FILE_ID: AtomicU64 = AtomicU64::new(0);
const TEST_PASSWORD: &str = "correct horse battery staple";

struct TestFile(PathBuf);

impl TestFile {
    fn new() -> Self {
        let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("re-load-query-test-{}-{id}.db", std::process::id()));
        let _ = fs::remove_file(&path);
        Self(path)
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn executes_put_get_and_delete() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();

    assert_eq!(
        query::execute(&mut db, r#"PUT "user" "Re-load""#).unwrap(),
        QueryResult::Applied
    );
    assert_eq!(
        query::execute(&mut db, r#"GET "user";"#).unwrap(),
        QueryResult::Value(Some(b"Re-load".to_vec()))
    );
    assert_eq!(
        query::execute(&mut db, r#"DELETE "user""#).unwrap(),
        QueryResult::Applied
    );
    assert_eq!(
        query::execute(&mut db, r#"GET "user""#).unwrap(),
        QueryResult::Value(None)
    );
}

#[test]
fn executes_mutation_batches_atomically() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();

    assert_eq!(
        query::execute_batch(
            &mut db,
            r#"PUT "batch:a" "one"; PUT "batch:b" "two"; DELETE "missing""#,
        )
        .unwrap(),
        QueryResult::Applied
    );
    assert_eq!(db.get(b"batch:a"), Some(b"one".as_slice()));
    assert_eq!(db.get(b"batch:b"), Some(b"two".as_slice()));

    assert!(matches!(
        query::execute_batch(&mut db, r#"PUT "ok" "value"; GET "ok""#),
        Err(QueryError::ResourceLimit(_))
    ));
}

#[test]
fn scans_matching_records_in_bytewise_key_order() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();
    query::execute(&mut db, r#"PUT "user:b" "second""#).unwrap();
    query::execute(&mut db, r#"PUT "other" "ignored""#).unwrap();
    query::execute(&mut db, r#"PUT "user:a" "first""#).unwrap();

    assert_eq!(
        query::execute(&mut db, r#"SCAN PREFIX "user:""#).unwrap(),
        QueryResult::Rows(vec![
            (b"user:a".to_vec(), b"first".to_vec()),
            (b"user:b".to_vec(), b"second".to_vec()),
        ])
    );
    assert_eq!(
        query::execute(&mut db, r#"SCAN PREFIX """#).unwrap(),
        QueryResult::Rows(vec![
            (b"other".to_vec(), b"ignored".to_vec()),
            (b"user:a".to_vec(), b"first".to_vec()),
            (b"user:b".to_vec(), b"second".to_vec()),
        ])
    );
}

#[test]
fn parses_unicode_and_supported_escapes() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();

    query::execute(&mut db, r#"PUT "schlüssel" "Zeile 1\nZeile 2 \"ok\"""#).unwrap();
    assert_eq!(
        query::execute(&mut db, r#"GET "schlüssel""#).unwrap(),
        QueryResult::Value(Some("Zeile 1\nZeile 2 \"ok\"".as_bytes().to_vec()))
    );
}

#[test]
fn rejects_unknown_commands_extra_statements_and_invalid_literals() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();

    for query in [
        r#"SELECT "key""#,
        r#"GET "key"; DELETE "key""#,
        r#"PUT "" "value""#,
        r#"PUT "key" "\q""#,
        r#"GET"key""#,
        r#"SCAN "key""#,
    ] {
        assert!(matches!(
            query::execute(&mut db, query),
            Err(QueryError::Parse(_)),
        ));
    }
    assert!(db.is_empty());
}

#[test]
fn rejects_unescaped_control_characters() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();
    let error = query::execute(&mut db, "PUT \"key\" \"line\nbreak\"").unwrap_err();
    assert!(matches!(error, QueryError::Parse(_)));
    assert!(db.is_empty());
}

#[test]
fn rejects_oversized_query() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();
    let query = " ".repeat(1024 * 1024 + 1);

    assert!(matches!(
        query::execute(&mut db, &query),
        Err(QueryError::Parse(_)),
    ));
    assert!(db.is_empty());
}

#[test]
fn accepts_query_exactly_at_the_supported_input_limit() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();
    let suffix = r#"PUT "boundary" "value""#;
    let query = format!("{}{}", " ".repeat(1024 * 1024 - suffix.len()), suffix);

    assert_eq!(query.len(), 1024 * 1024);
    assert_eq!(
        query::execute(&mut db, &query).unwrap(),
        QueryResult::Applied
    );
    assert_eq!(
        query::execute(&mut db, r#"GET "boundary""#).unwrap(),
        QueryResult::Value(Some(b"value".to_vec()))
    );
}

#[test]
fn rejects_malformed_strings_and_escapes_at_eof_without_mutation() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();

    for query in [
        r#"PUT "key" "unterminated"#,
        r#"PUT "key" "trailing\"#,
        r#"PUT "key" "unsupported\q"#,
    ] {
        assert!(
            matches!(query::execute(&mut db, query), Err(QueryError::Parse(_)),),
            "malformed query unexpectedly executed: {query:?}"
        );
        assert!(db.is_empty(), "malformed query mutated database: {query:?}");
    }
}

#[test]
fn rejects_empty_and_malformedly_adjacent_statements_without_mutation() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();

    for query in [
        "",
        " ",
        ";",
        ";;",
        r#"GET"key""#,
        r#"PUT "key""value""#,
        r#"SCAN"PREFIX "key""#,
        r#"SCAN PREFIX"key""#,
        r#"SCAN PREFIX "key";;"#,
        r#""key""#,
    ] {
        assert!(
            matches!(query::execute(&mut db, query), Err(QueryError::Parse(_)),),
            "malformed query unexpectedly executed: {query:?}"
        );
        assert!(db.is_empty(), "malformed query mutated database: {query:?}");
    }
}

#[test]
fn rejects_excessive_query_tokens() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();
    let query = ";".repeat(65);

    assert!(matches!(
        query::execute(&mut db, &query),
        Err(QueryError::Parse(_)),
    ));
    assert!(db.is_empty());
}

#[test]
fn scan_rejects_more_than_1000_rows_in_one_batch() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();
    let mutations = (0..1001)
        .map(|index| Mutation::Put {
            key: format!("key-{index:04}").into_bytes(),
            value: b"value".to_vec(),
        })
        .collect::<Vec<_>>();
    db.write_batch(mutations).unwrap();

    assert!(matches!(
        query::execute(&mut db, r#"SCAN PREFIX """#),
        Err(QueryError::ResourceLimit(_)),
    ));
}

#[test]
fn scan_rejects_cumulative_raw_byte_limit() {
    let file = TestFile::new();
    let mut db = Database::create_encrypted(&file.0, TEST_PASSWORD).unwrap();
    db.write_batch([
        Mutation::Put {
            key: b"a".to_vec(),
            value: vec![b'a'; 9 * 1024 * 1024],
        },
        Mutation::Put {
            key: b"b".to_vec(),
            value: vec![b'b'; 9 * 1024 * 1024],
        },
    ])
    .unwrap();

    assert!(matches!(
        query::execute(&mut db, r#"SCAN PREFIX """#),
        Err(QueryError::ResourceLimit(_)),
    ));
}
