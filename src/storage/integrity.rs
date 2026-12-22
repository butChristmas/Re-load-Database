use crate::crypto::NONCE_LEN;
use crate::storage::format::{Header, HEADER_LEN, HEADER_PREFIX_LEN};

const FRAME_AAD_LEN: usize = HEADER_LEN + 4 + NONCE_LEN;

pub(crate) fn verifier_aad(header: &Header) -> &[u8] {
    &header[..HEADER_PREFIX_LEN]
}

pub(crate) fn frame_aad(
    header: &Header,
    length_bytes: &[u8; 4],
    nonce: &[u8; NONCE_LEN],
) -> [u8; FRAME_AAD_LEN] {
    let mut aad = [0; FRAME_AAD_LEN];
    aad[..HEADER_LEN].copy_from_slice(header);
    aad[HEADER_LEN..HEADER_LEN + 4].copy_from_slice(length_bytes);
    aad[HEADER_LEN + 4..].copy_from_slice(nonce);
    aad
}
