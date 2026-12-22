use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

const VERIFY_CHUNK_SIZE: usize = 64 * 1024;

pub(super) fn verify_copy(
    source: &mut File,
    backup: &mut File,
    expected_len: u64,
) -> io::Result<()> {
    if source.metadata()?.len() != expected_len || backup.metadata()?.len() != expected_len {
        return Err(invalid_data("backup length does not match the database"));
    }

    source.seek(SeekFrom::Start(0))?;
    backup.seek(SeekFrom::Start(0))?;
    let mut source_buffer = [0; VERIFY_CHUNK_SIZE];
    let mut backup_buffer = [0; VERIFY_CHUNK_SIZE];
    let mut remaining = expected_len;

    while remaining > 0 {
        let chunk_len = remaining.min(VERIFY_CHUNK_SIZE as u64) as usize;
        source.read_exact(&mut source_buffer[..chunk_len])?;
        backup.read_exact(&mut backup_buffer[..chunk_len])?;
        if source_buffer[..chunk_len] != backup_buffer[..chunk_len] {
            return Err(invalid_data("backup content does not match the database"));
        }
        remaining -= chunk_len as u64;
    }

    if source.metadata()?.len() != expected_len || backup.metadata()?.len() != expected_len {
        return Err(invalid_data("backup length changed during verification"));
    }

    Ok(())
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
