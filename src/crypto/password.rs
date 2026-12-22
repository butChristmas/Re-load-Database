use std::io;

use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

use crate::crypto::keys::KEY_LEN;

pub(crate) const MIN_PASSWORD_LEN: usize = 12;
pub(crate) const MAX_PASSWORD_LEN: usize = 1024;
const ARGON2_MEMORY_KIB: u32 = 19 * 1024;
const ARGON2_ITERATIONS: u32 = 2;
const ARGON2_LANES: u32 = 1;

pub(crate) fn validate(password: &str) -> io::Result<()> {
    let len = password.len();
    if !(MIN_PASSWORD_LEN..=MAX_PASSWORD_LEN).contains(&len) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("passphrase must be between {MIN_PASSWORD_LEN} and {MAX_PASSWORD_LEN} bytes"),
        ));
    }
    Ok(())
}

pub(crate) fn derive_key(password: &str, salt: &[u8]) -> io::Result<Zeroizing<[u8; KEY_LEN]>> {
    let params = Params::new(
        ARGON2_MEMORY_KIB,
        ARGON2_ITERATIONS,
        ARGON2_LANES,
        Some(KEY_LEN),
    )
    .map_err(io::Error::other)?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0; KEY_LEN]);
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(io::Error::other)?;
    Ok(key)
}
