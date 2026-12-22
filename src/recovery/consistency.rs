use std::io;

pub(crate) fn validate_sequence(actual: u64, expected: u64) -> io::Result<()> {
    if actual == expected {
        return Ok(());
    }

    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "unexpected transaction sequence",
    ))
}

#[cfg(test)]
mod tests {
    use super::validate_sequence;

    #[test]
    fn accepts_the_expected_sequence_and_rejects_gaps() {
        assert!(validate_sequence(3, 3).is_ok());
        assert_eq!(
            validate_sequence(4, 3).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }
}
