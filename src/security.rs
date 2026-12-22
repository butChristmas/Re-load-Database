use std::collections::{HashMap, HashSet};
use std::io;
use std::time::{Duration, Instant};

use crate::crypto::{derive_key, validate, KEY_LEN};
use subtle::ConstantTimeEq;

const SALT_LEN: usize = 16;
const ACCOUNT_ID_BYTES: usize = 8;
const SESSION_ID_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Role {
    SystemAdministrator,
    SecurityAdministrator,
    DatabaseAdministrator,
    DataManager,
    Reader,
    BackupOperator,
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AccountId(pub u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionId(pub Vec<u8>);

#[derive(Clone)]
struct Credential {
    salt: [u8; SALT_LEN],
    hash: [u8; KEY_LEN],
}

#[derive(Clone)]
pub struct Account {
    id: AccountId,
    name: String,
    credential: Credential,
    roles: HashSet<Role>,
    active: bool,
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

    pub fn set_active(&mut self, id: AccountId, active: bool) -> io::Result<()> {
        self.accounts
            .get_mut(&id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "account not found"))?
            .set_active(active);
        Ok(())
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
}
