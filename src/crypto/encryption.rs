use std::io;

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::XNonce;

use crate::crypto::DataKey;

pub(crate) const NONCE_LEN: usize = 24;
pub(crate) const TAG_LEN: usize = 16;

pub(crate) fn random_nonce() -> io::Result<[u8; NONCE_LEN]> {
    let mut nonce = [0; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(io::Error::other)?;
    Ok(nonce)
}

pub(crate) fn encrypt(
    key: &DataKey,
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    plaintext: &[u8],
) -> io::Result<Vec<u8>> {
    let nonce = XNonce::from(*nonce);
    key.cipher()?
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| io::Error::other("authenticated encryption failed"))
}

pub(crate) fn decrypt(
    key: &DataKey,
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    ciphertext: &[u8],
) -> io::Result<Vec<u8>> {
    let nonce = XNonce::from(*nonce);
    key.cipher()?
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "database authentication failed; wrong passphrase or damaged data",
            )
        })
}
