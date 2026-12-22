use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use zeroize::Zeroizing;

use crate::crypto::{decrypt, encrypt, random_nonce, DataKey, NONCE_LEN, TAG_LEN};
use crate::storage::integrity::{frame_aad, verifier_aad};
use crate::storage::records::{
    decode_transaction, encode_transaction, validate_operations, Operation,
};

pub(crate) const MAGIC: &[u8; 8] = b"RLOADDB\0";
pub(crate) const FORMAT_VERSION: u16 = 2;
pub(crate) const SALT_LEN: usize = 16;
pub(crate) const HEADER_PREFIX_LEN: usize = 8 + 2 + 2 + SALT_LEN + NONCE_LEN;
pub(crate) const HEADER_LEN: usize = HEADER_PREFIX_LEN + TAG_LEN;
pub(crate) const MAX_FRAME_LEN: usize = 64 * 1024 * 1024;
pub(crate) const MAX_CIPHERTEXT_LEN: usize = MAX_FRAME_LEN + TAG_LEN;
pub(crate) const MAX_KEY_LEN: usize = 64 * 1024;
pub(crate) const MAX_VALUE_LEN: usize = 16 * 1024 * 1024;
pub(crate) const MAX_OPERATIONS: usize = 100_000;

pub(crate) type Header = [u8; HEADER_LEN];

pub(crate) fn make_header(password: &str) -> io::Result<(Header, DataKey)> {
    let mut header = [0; HEADER_LEN];
    header[..8].copy_from_slice(MAGIC);
    header[8..10].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
    header[10..12].copy_from_slice(&(HEADER_LEN as u16).to_le_bytes());
    getrandom::fill(&mut header[12..12 + SALT_LEN]).map_err(io::Error::other)?;

    let nonce_start = 12 + SALT_LEN;
    let nonce_end = nonce_start + NONCE_LEN;
    getrandom::fill(&mut header[nonce_start..nonce_end]).map_err(io::Error::other)?;
    let key = DataKey::derive(password, &header[12..12 + SALT_LEN])?;
    let nonce: [u8; NONCE_LEN] = header[nonce_start..nonce_end]
        .try_into()
        .map_err(|_| invalid_data("invalid verifier nonce"))?;
    let verifier = encrypt(&key, &nonce, verifier_aad(&header), &[])?;
    if verifier.len() != TAG_LEN {
        return Err(io::Error::other("unexpected verifier length"));
    }
    header[HEADER_PREFIX_LEN..].copy_from_slice(&verifier);
    Ok((header, key))
}

pub(crate) fn read_header(file: &mut File, password: &str) -> io::Result<(Header, DataKey)> {
    let mut header = [0; HEADER_LEN];
    file.seek(SeekFrom::Start(0))?;
    if let Err(error) = file.read_exact(&mut header) {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            return Err(invalid_data("truncated database header"));
        }
        return Err(error);
    }
    if &header[..8] != MAGIC {
        return Err(invalid_data("invalid database file magic"));
    }
    let version = u16::from_le_bytes([header[8], header[9]]);
    if version != FORMAT_VERSION {
        return Err(invalid_data("unsupported or unencrypted database format"));
    }
    let header_len = u16::from_le_bytes([header[10], header[11]]) as usize;
    if header_len != HEADER_LEN {
        return Err(invalid_data("invalid database header length"));
    }

    let salt_end = 12 + SALT_LEN;
    let key = DataKey::derive(password, &header[12..salt_end])?;
    let nonce_end = salt_end + NONCE_LEN;
    let nonce: [u8; NONCE_LEN] = header[salt_end..nonce_end]
        .try_into()
        .map_err(|_| invalid_data("invalid verifier nonce"))?;
    let verifier = decrypt(
        &key,
        &nonce,
        verifier_aad(&header),
        &header[HEADER_PREFIX_LEN..],
    )?;
    if !verifier.is_empty() {
        return Err(invalid_data("invalid database header verifier"));
    }
    Ok((header, key))
}

pub(crate) fn encode_frame(
    sequence: u64,
    operations: &[Operation],
    key: &DataKey,
    header: &Header,
) -> io::Result<Vec<u8>> {
    validate_operations(operations)?;
    let plaintext = encode_transaction(sequence, operations)?;
    let ciphertext_len = plaintext
        .len()
        .checked_add(TAG_LEN)
        .ok_or_else(|| invalid_input("transaction exceeds the maximum supported size"))?;
    if ciphertext_len > MAX_CIPHERTEXT_LEN {
        return Err(invalid_input(
            "transaction exceeds the maximum supported size",
        ));
    }
    let length_bytes = u32::try_from(ciphertext_len)
        .map_err(|_| invalid_input("transaction exceeds the maximum supported size"))?
        .to_le_bytes();
    let nonce = random_nonce()?;
    let aad = frame_aad(header, &length_bytes, &nonce);
    let ciphertext = encrypt(key, &nonce, &aad, &plaintext)?;
    if ciphertext.len() != ciphertext_len {
        return Err(io::Error::other("unexpected encrypted frame length"));
    }

    let mut frame = Vec::with_capacity(4 + NONCE_LEN + ciphertext.len());
    frame.extend_from_slice(&length_bytes);
    frame.extend_from_slice(&nonce);
    frame.extend_from_slice(&ciphertext);
    Ok(frame)
}

pub(crate) fn decode_frame(
    length_bytes: &[u8; 4],
    nonce: &[u8; NONCE_LEN],
    ciphertext: &[u8],
    key: &DataKey,
    header: &Header,
) -> io::Result<(u64, Vec<Operation>)> {
    let aad = frame_aad(header, length_bytes, nonce);
    let plaintext = Zeroizing::new(decrypt(key, nonce, &aad, ciphertext)?);
    decode_transaction(&plaintext)
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
