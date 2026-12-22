use std::io;

use chacha20poly1305::{KeyInit, XChaCha20Poly1305};
use zeroize::Zeroizing;

use crate::crypto::password;

pub(crate) const KEY_LEN: usize = 32;

pub(crate) struct DataKey(Zeroizing<[u8; KEY_LEN]>);

impl DataKey {
    pub(crate) fn derive(password: &str, salt: &[u8]) -> io::Result<Self> {
        password::validate(password)?;
        Ok(Self(password::derive_key(password, salt)?))
    }

    pub(crate) fn cipher(&self) -> io::Result<XChaCha20Poly1305> {
        XChaCha20Poly1305::new_from_slice(&*self.0)
            .map_err(|_| io::Error::other("invalid encryption key length"))
    }
}
