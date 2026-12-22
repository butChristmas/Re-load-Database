use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::crypto::{decrypt, encrypt, random_nonce, DataKey, NONCE_LEN};
use blake2::{Blake2s256, Digest};
use serde::{Deserialize, Serialize};

const AUDIT_SIDECAR_MAGIC: &[u8; 8] = b"RLAUD\0\0\0";
const AUDIT_SALT_LEN: usize = 16;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AuditEvent {
    pub sequence: u64,
    pub timestamp_unix_ms: u64,
    pub actor: Option<String>,
    pub session: Option<String>,
    pub action: String,
    pub resource: String,
    pub result: String,
    pub previous_hash: [u8; 32],
    pub hash: [u8; 32],
}

#[derive(Default)]
pub struct AuditLog {
    events: Vec<AuditEvent>,
}

impl AuditLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn append(
        &mut self,
        actor: Option<&str>,
        session: Option<&str>,
        action: &str,
        resource: &str,
        result: &str,
    ) -> io::Result<AuditEvent> {
        if action.is_empty() || resource.is_empty() || result.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "audit action, resource and result must not be empty",
            ));
        }
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis();
        let timestamp = u64::try_from(timestamp)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "audit timestamp overflow"))?;
        let sequence = self.events.len() as u64 + 1;
        let previous_hash = self
            .events
            .last()
            .map(|event| event.hash)
            .unwrap_or([0; 32]);
        let event = AuditEvent {
            sequence,
            timestamp_unix_ms: timestamp,
            actor: actor.map(str::to_owned),
            session: session.map(str::to_owned),
            action: action.to_owned(),
            resource: resource.to_owned(),
            result: result.to_owned(),
            previous_hash,
            hash: [0; 32],
        };
        let mut event = event;
        event.hash = event_hash(&event);
        self.events.push(event.clone());
        Ok(event)
    }

    pub fn events(&self) -> &[AuditEvent] {
        &self.events
    }

    pub fn verify(&self) -> io::Result<()> {
        let mut previous = [0u8; 32];
        for (index, event) in self.events.iter().enumerate() {
            let expected_sequence = u64::try_from(index + 1).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "audit sequence overflow")
            })?;
            if event.sequence != expected_sequence
                || event.previous_hash != previous
                || event.hash != event_hash(event)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "audit chain verification failed",
                ));
            }
            previous = event.hash;
        }
        Ok(())
    }

    pub fn save(&self, path: impl AsRef<Path>, password: &str) -> io::Result<()> {
        let plaintext = serde_json::to_vec(self.events())
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut salt = [0u8; AUDIT_SALT_LEN];
        getrandom::fill(&mut salt).map_err(io::Error::other)?;
        let nonce = random_nonce()?;
        let key = DataKey::derive(password, &salt)?;
        let ciphertext = encrypt(&key, &nonce, AUDIT_SIDECAR_MAGIC, &plaintext)?;
        let mut image = Vec::new();
        image.extend_from_slice(AUDIT_SIDECAR_MAGIC);
        image.extend_from_slice(&salt);
        image.extend_from_slice(&nonce);
        image.extend_from_slice(&ciphertext);
        let path = path.as_ref();
        let temporary = path.with_file_name(format!(
            ".{}.tmp",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("audit")
        ));
        std::fs::write(&temporary, &image)?;
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        if let Err(error) = std::fs::rename(&temporary, path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
        Ok(())
    }

    pub fn load(path: impl AsRef<Path>, password: &str) -> io::Result<Self> {
        let header_len = 8 + AUDIT_SALT_LEN + NONCE_LEN;
        let image = std::fs::read(path)?;
        if image.len() < header_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "audit sidecar is truncated",
            ));
        }
        if &image[..8] != AUDIT_SIDECAR_MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid audit sidecar header",
            ));
        }
        let salt = &image[8..8 + AUDIT_SALT_LEN];
        let nonce_start = 8 + AUDIT_SALT_LEN;
        let nonce = image[nonce_start..nonce_start + NONCE_LEN]
            .try_into()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid audit nonce"))?;
        let key = DataKey::derive(password, salt)?;
        let plaintext = decrypt(&key, nonce, AUDIT_SIDECAR_MAGIC, &image[header_len..])?;
        let events: Vec<AuditEvent> = serde_json::from_slice(&plaintext)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let log = Self { events };
        log.verify()?;
        Ok(log)
    }
}

fn event_hash(event: &AuditEvent) -> [u8; 32] {
    let mut hasher = Blake2s256::new();
    update_u64(&mut hasher, event.sequence);
    update_u64(&mut hasher, event.timestamp_unix_ms);
    update_optional(&mut hasher, event.actor.as_deref());
    update_optional(&mut hasher, event.session.as_deref());
    update_text(&mut hasher, &event.action);
    update_text(&mut hasher, &event.resource);
    update_text(&mut hasher, &event.result);
    hasher.update(event.previous_hash);
    hasher.finalize().into()
}

fn update_u64(hasher: &mut Blake2s256, value: u64) {
    hasher.update(value.to_le_bytes());
}

fn update_optional(hasher: &mut Blake2s256, value: Option<&str>) {
    hasher.update([u8::from(value.is_some())]);
    if let Some(value) = value {
        update_text(hasher, value);
    }
}

fn update_text(hasher: &mut Blake2s256, value: &str) {
    update_u64(hasher, u64::try_from(value.len()).unwrap_or(u64::MAX));
    hasher.update(value.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_chain_verifies_and_detects_tampering() {
        let mut log = AuditLog::new();
        log.append(
            Some("account-1"),
            None,
            "account.create",
            "account:account-1",
            "success",
        )
        .unwrap();
        log.append(
            Some("account-1"),
            Some("session-1"),
            "database.backup",
            "database",
            "success",
        )
        .unwrap();
        log.verify().unwrap();

        log.events[0].hash[0] ^= 1;
        assert!(log.verify().is_err());
    }

    #[test]
    fn audit_sidecar_round_trips_and_verifies() {
        let dir = std::env::temp_dir().join(format!("re-load-audit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.bin");
        let mut log = AuditLog::new();
        log.append(
            Some("account-1"),
            None,
            "account.create",
            "account:account-1",
            "success",
        )
        .unwrap();
        log.save(&path, "correct horse battery staple").unwrap();
        let loaded = AuditLog::load(&path, "correct horse battery staple").unwrap();
        loaded.verify().unwrap();
        assert_eq!(loaded.events(), log.events());
        assert!(AuditLog::load(&path, "wrong horse battery staple").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
