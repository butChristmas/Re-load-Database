/// Result of executing a query.
#[derive(Debug, Eq, PartialEq)]
pub enum QueryResult {
    /// A mutation completed and was durably appended.
    Applied,
    /// The key's value, or `None` when the key is not present.
    Value(Option<Vec<u8>>),
    /// Records matching a prefix, in bytewise key order.
    Rows(Vec<(Vec<u8>, Vec<u8>)>),
}

#[derive(Debug)]
pub(super) enum Statement {
    Put {
        key: Vec<u8>,
        value: Vec<u8>,
        key_position: usize,
        value_position: usize,
    },
    Get {
        key: Vec<u8>,
        key_position: usize,
    },
    Delete {
        key: Vec<u8>,
        key_position: usize,
    },
    ScanPrefix {
        prefix: Vec<u8>,
        prefix_position: usize,
    },
}
