use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::crypto::{
    decrypt, derive_key, encrypt, random_nonce, validate, DataKey, KEY_LEN, NONCE_LEN,
};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use subtle::ConstantTimeEq;

const SALT_LEN: usize = 16;
const ACCOUNT_ID_BYTES: usize = 8;
const SESSION_ID_BYTES: usize = 32;
const SECURITY_SIDECAR_MAGIC: &[u8; 8] = b"RLSEC\0\0\0";
const SECURITY_SIDECAR_HEADER_LEN: usize = 8 + SALT_LEN + NONCE_LEN;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Role {
    SystemAdministrator,
    SecurityAdministrator,
    DatabaseAdministrator,
    DataManager,
    Reader,
    BackupOperator,
}

impl std::fmt::Display for Role {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::SystemAdministrator => "system-administrator",
            Self::SecurityAdministrator => "security-administrator",
            Self::DatabaseAdministrator => "database-administrator",
            Self::DataManager => "data-manager",
            Self::Reader => "reader",
            Self::BackupOperator => "backup-operator",
        })
    }
}

impl std::str::FromStr for Role {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "system-administrator" => Ok(Self::SystemAdministrator),
            "security-administrator" => Ok(Self::SecurityAdministrator),
            "database-administrator" => Ok(Self::DatabaseAdministrator),
            "data-manager" => Ok(Self::DataManager),
            "reader" => Ok(Self::Reader),
            "backup-operator" => Ok(Self::BackupOperator),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Read,
    Write,
    Delete,
    Scan,
    Verify,
    Backup,
    Restore,
    Administer,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct AccountId(pub u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionId(pub Vec<u8>);

#[derive(Clone, Deserialize, Serialize)]
struct Credential {
    salt: [u8; SALT_LEN],
    hash: [u8; KEY_LEN],
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Account {
    id: AccountId,
    name: String,
    credential: Credential,
    roles: HashSet<Role>,
    active: bool,
    #[serde(default)]
    mfa_secret: Option<Vec<u8>>,
}

impl Account {
    pub fn id(&self) -> AccountId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn roles(&self) -> Vec<Role> {
        let mut roles: Vec<Role> = self.roles.iter().copied().collect();
        roles.sort_by_key(|role| format!("{role:?}"));
        roles
    }

    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    pub fn mfa_enabled(&self) -> bool {
        self.mfa_secret.is_some()
    }
}

#[derive(Default)]
pub struct AccountStore {
    accounts: HashMap<AccountId, Account>,
    names: HashMap<String, AccountId>,
}

impl AccountStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn create(
        &mut self,
        name: impl AsRef<str>,
        password: &str,
        roles: &[Role],
    ) -> io::Result<AccountId> {
        let name = name.as_ref();
        if name.is_empty() || name.len() > 256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "account name must contain between 1 and 256 bytes",
            ));
        }
        if self.names.contains_key(name) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "account name already exists",
            ));
        }
        validate(password)?;
        let mut salt = [0u8; SALT_LEN];
        getrandom::fill(&mut salt).map_err(io::Error::other)?;
        let hash = *derive_key(password, &salt)?;
        let id = random_account_id()?;
        let account = Account {
            id,
            name: name.to_owned(),
            credential: Credential { salt, hash },
            roles: roles.iter().copied().collect(),
            active: true,
            mfa_secret: None,
        };
        self.names.insert(name.to_owned(), id);
        self.accounts.insert(id, account);
        Ok(id)
    }

    pub fn authenticate(&self, name: &str, password: &str) -> io::Result<AccountId> {
        let id = self.names.get(name).copied().ok_or_else(|| {
            io::Error::new(io::ErrorKind::PermissionDenied, "invalid credentials")
        })?;
        let account = self.accounts.get(&id).ok_or_else(|| {
            io::Error::new(io::ErrorKind::PermissionDenied, "invalid credentials")
        })?;
        if !account.active {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "account inactive",
            ));
        }
        let candidate = derive_key(password, &account.credential.salt)
            .map_err(|_| io::Error::new(io::ErrorKind::PermissionDenied, "invalid credentials"))?;
        if bool::from(
            candidate
                .as_slice()
                .ct_eq(account.credential.hash.as_slice()),
        ) {
            Ok(id)
        } else {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "invalid credentials",
            ))
        }
    }

    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.get(&id)
    }

    pub fn account_id_by_name(&self, name: &str) -> Option<AccountId> {
        self.names.get(name).copied()
    }

    pub fn accounts(&self) -> impl Iterator<Item = &Account> {
        self.accounts.values()
    }

    pub fn set_active(&mut self, id: AccountId, active: bool) -> io::Result<()> {
        self.accounts
            .get_mut(&id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "account not found"))?
            .set_active(active);
        Ok(())
    }

    pub fn set_roles(&mut self, id: AccountId, roles: &[Role]) -> io::Result<()> {
        let account = self
            .accounts
            .get_mut(&id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "account not found"))?;
        account.roles = roles.iter().copied().collect();
        Ok(())
    }

    pub fn enroll_mfa(&mut self, id: AccountId) -> io::Result<String> {
        let account = self
            .accounts
            .get_mut(&id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "account not found"))?;
        let mut secret = vec![0u8; 20];
        getrandom::fill(&mut secret).map_err(io::Error::other)?;
        let provision = data_encoding::BASE32_NOPAD.encode(&secret);
        account.mfa_secret = Some(secret);
        Ok(provision)
    }

    pub fn mfa_required(&self, id: AccountId) -> bool {
        self.accounts
            .get(&id)
            .is_some_and(|account| account.mfa_enabled())
    }

    pub fn verify_mfa(&self, id: AccountId, candidate: &str) -> io::Result<bool> {
        let account = self
            .accounts
            .get(&id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "account not found"))?;
        let Some(secret_bytes) = account.mfa_secret.as_deref() else {
            return Ok(true);
        };
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        let counter = timestamp / 30;
        for offset in [
            counter,
            counter.saturating_sub(1),
            counter.saturating_add(1),
        ] {
            if let Some(code) = totp_sha1(secret_bytes, offset) {
                if candidate.len() == code.len()
                    && bool::from(candidate.as_bytes().ct_eq(code.as_bytes()))
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn save(&self, path: impl AsRef<Path>, password: &str) -> io::Result<()> {
        let mut accounts: Vec<Account> = self.accounts.values().cloned().collect();
        accounts.sort_by_key(|account| account.id.0);
        let plaintext = serde_json::to_vec(&accounts)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut salt = [0u8; SALT_LEN];
        getrandom::fill(&mut salt).map_err(io::Error::other)?;
        let nonce = random_nonce()?;
        let key = DataKey::derive(password, &salt)?;
        let ciphertext = encrypt(&key, &nonce, SECURITY_SIDECAR_MAGIC, &plaintext)?;

        let mut image = Vec::with_capacity(SECURITY_SIDECAR_HEADER_LEN + ciphertext.len());
        image.extend_from_slice(SECURITY_SIDECAR_MAGIC);
        image.extend_from_slice(&salt);
        image.extend_from_slice(&nonce);
        image.extend_from_slice(&ciphertext);

        let path = path.as_ref();
        let temporary = path.with_file_name(format!(
            ".{}.tmp",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("security")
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
        let image = std::fs::read(path)?;
        if image.len() < SECURITY_SIDECAR_HEADER_LEN {
            return Err(invalid_data("security sidecar is truncated"));
        }
        if &image[..8] != SECURITY_SIDECAR_MAGIC {
            return Err(invalid_data("invalid security sidecar header"));
        }
        let salt = &image[8..8 + SALT_LEN];
        let nonce_start = 8 + SALT_LEN;
        let nonce = image[nonce_start..nonce_start + NONCE_LEN]
            .try_into()
            .map_err(|_| invalid_data("invalid security sidecar nonce"))?;
        let ciphertext = &image[SECURITY_SIDECAR_HEADER_LEN..];
        let key = DataKey::derive(password, salt)?;
        let plaintext = decrypt(&key, nonce, SECURITY_SIDECAR_MAGIC, ciphertext)?;
        let accounts: Vec<Account> = serde_json::from_slice(&plaintext)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

        let mut store = AccountStore::new();
        for account in accounts {
            if store.names.contains_key(&account.name) || store.accounts.contains_key(&account.id) {
                return Err(invalid_data("duplicate account in security sidecar"));
            }
            store.names.insert(account.name.clone(), account.id);
            store.accounts.insert(account.id, account);
        }
        Ok(store)
    }

    pub fn authorize(&self, id: AccountId, action: Action, key: &[u8]) -> bool {
        let Some(account) = self.accounts.get(&id) else {
            return false;
        };
        if !account.active {
            return false;
        }

        account.roles.iter().any(|role| {
            role_allows(*role, action)
                && match action {
                    Action::Read | Action::Write | Action::Delete | Action::Scan => {
                        key.len() <= crate::storage::MAX_KEY_LEN
                    }
                    _ => true,
                }
        })
    }
}

fn role_allows(role: Role, action: Action) -> bool {
    match role {
        Role::SystemAdministrator => true,
        Role::SecurityAdministrator => {
            matches!(action, Action::Administer | Action::Verify)
        }
        Role::DatabaseAdministrator => {
            matches!(
                action,
                Action::Read
                    | Action::Write
                    | Action::Delete
                    | Action::Scan
                    | Action::Verify
                    | Action::Administer
            )
        }
        Role::DataManager => matches!(
            action,
            Action::Read | Action::Write | Action::Delete | Action::Scan
        ),
        Role::Reader => matches!(action, Action::Read | Action::Scan),
        Role::BackupOperator => matches!(
            action,
            Action::Read | Action::Verify | Action::Backup | Action::Restore
        ),
    }
}

#[derive(Default)]
pub struct SessionManager {
    sessions: HashMap<Vec<u8>, (AccountId, Instant)>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn issue(&mut self, account: AccountId, ttl: Duration) -> io::Result<SessionId> {
        let mut bytes = vec![0u8; SESSION_ID_BYTES];
        getrandom::fill(&mut bytes).map_err(io::Error::other)?;
        let id = SessionId(bytes);
        self.sessions
            .insert(id.0.clone(), (account, Instant::now() + ttl));
        Ok(id)
    }

    pub fn account(&mut self, id: &SessionId) -> Option<AccountId> {
        let now = Instant::now();
        let (account, expires) = self.sessions.get(&id.0)?;
        if now >= *expires {
            self.sessions.remove(&id.0);
            return None;
        }
        Some(*account)
    }

    pub fn revoke(&mut self, id: &SessionId) {
        self.sessions.remove(&id.0);
    }
}

fn random_account_id() -> io::Result<AccountId> {
    let mut bytes = [0u8; ACCOUNT_ID_BYTES];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(AccountId(u64::from_le_bytes(bytes)))
}

fn totp_sha1(secret: &[u8], counter: u64) -> Option<String> {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).ok()?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[digest.len() - 1] & 0x0f) as usize;
    if offset > digest.len().saturating_sub(4) {
        return None;
    }
    let binary = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    Some(format!("{:06}", binary % 1_000_000))
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_authentication_and_authorization_are_default_deny() {
        let mut accounts = AccountStore::new();
        let reader = accounts
            .create("reader", "correct horse battery staple", &[Role::Reader])
            .unwrap();
        assert_eq!(
            accounts
                .authenticate("reader", "correct horse battery staple")
                .unwrap(),
            reader
        );
        assert!(accounts.authorize(reader, Action::Read, b"key"));
        assert!(accounts.authorize(reader, Action::Scan, b""));
        assert!(!accounts.authorize(reader, Action::Write, b"key"));
        assert!(!accounts.authorize(AccountId(u64::MAX), Action::Read, b"key"));
    }

    #[test]
    fn inactive_account_is_rejected_and_sessions_expire() {
        let mut accounts = AccountStore::new();
        let id = accounts
            .create(
                "admin",
                "correct horse battery staple",
                &[Role::SystemAdministrator],
            )
            .unwrap();
        accounts.set_active(id, false).unwrap();
        assert!(accounts
            .authenticate("admin", "correct horse battery staple")
            .is_err());

        let mut sessions = SessionManager::new();
        let session = sessions.issue(id, Duration::ZERO).unwrap();
        assert_eq!(sessions.account(&session), None);
    }

    #[test]
    fn security_sidecar_round_trips_encrypted_accounts() {
        let dir = std::env::temp_dir().join(format!(
            "re-load-security-{}-{}",
            std::process::id(),
            random_account_id().unwrap().0
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("accounts.security");
        let mut accounts = AccountStore::new();
        accounts
            .create(
                "admin",
                "correct horse battery staple",
                &[Role::SystemAdministrator],
            )
            .unwrap();
        accounts
            .save(&path, "correct horse battery staple")
            .unwrap();

        let loaded = AccountStore::load(&path, "correct horse battery staple").unwrap();
        let id = loaded
            .authenticate("admin", "correct horse battery staple")
            .unwrap();
        assert_eq!(loaded.account(id).unwrap().name(), "admin");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mfa_enrollment_and_verification_work() {
        let mut accounts = AccountStore::new();
        let id = accounts
            .create("mfa-user", "correct horse battery staple", &[Role::Reader])
            .unwrap();
        let provision = accounts.enroll_mfa(id).unwrap();
        assert_eq!(
            data_encoding::BASE32_NOPAD
                .decode(provision.as_bytes())
                .unwrap()
                .len(),
            20
        );
        assert!(accounts.mfa_required(id));

        let secret_bytes = accounts.account(id).unwrap().mfa_secret.as_deref().unwrap();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let code = totp_sha1(secret_bytes, timestamp / 30).unwrap();
        assert!(accounts.verify_mfa(id, &code).unwrap());
    }
}
