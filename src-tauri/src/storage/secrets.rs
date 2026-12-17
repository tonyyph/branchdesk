//! Secret variable values: macOS Keychain (generic passwords), one item per
//! workspace / environment / variable. Never in SQLite, logs or IPC
//! diagnostics. The service name can be changed (`BRANCHDESK_KEYCHAIN_SERVICE`)
//! so the native smoke never touches the real app's items.

use std::collections::HashMap;
use std::sync::Mutex;

pub const DEFAULT_SERVICE: &str = "dev.branchdesk.desktop";

#[derive(Debug, Clone, PartialEq)]
pub struct SecretError(pub String);

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Keychain: {}", self.0)
    }
}

pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, account: &str, value: &str) -> Result<(), SecretError>;
    /// Removing an item that does not exist is fine.
    fn delete(&self, account: &str) -> Result<(), SecretError>;
}

/// `<workspace>/<env>/<variable>`
pub fn account(workspace_id: &str, env: &str, name: &str) -> String {
    format!("{workspace_id}/{env}/{name}")
}

pub struct Keychain {
    pub service: String,
}

impl Keychain {
    pub fn from_env() -> Self {
        Self {
            service: crate::harness::var("BRANCHDESK_KEYCHAIN_SERVICE")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_SERVICE.to_owned()),
        }
    }
}

const NOT_FOUND: i32 = -25300; // errSecItemNotFound

#[cfg(target_os = "macos")]
impl SecretStore for Keychain {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        match security_framework::passwords::get_generic_password(&self.service, account) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| SecretError("the stored value is not text".into())),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(SecretError(format!(
                "could not read a value (OSStatus {})",
                e.code()
            ))),
        }
    }

    fn set(&self, account: &str, value: &str) -> Result<(), SecretError> {
        security_framework::passwords::set_generic_password(
            &self.service,
            account,
            value.as_bytes(),
        )
        .map_err(|e| SecretError(format!("could not save a value (OSStatus {})", e.code())))
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        match security_framework::passwords::delete_generic_password(&self.service, account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            Err(e) => Err(SecretError(format!(
                "could not remove a value (OSStatus {})",
                e.code()
            ))),
        }
    }
}

/// For tests and the web preview.
#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(account)
            .cloned())
    }
    fn set(&self, account: &str, value: &str) -> Result<(), SecretError> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(account.to_owned(), value.to_owned());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(account);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trip() {
        let m = MemorySecrets::default();
        let a = account("ws_1", "local", "token");
        assert_eq!(a, "ws_1/local/token");
        assert_eq!(m.get(&a).unwrap(), None);
        m.set(&a, "s3").unwrap();
        assert_eq!(m.get(&a).unwrap().as_deref(), Some("s3"));
        m.delete(&a).unwrap();
        m.delete(&a).unwrap();
        assert_eq!(m.get(&a).unwrap(), None);
    }

    /// The real Keychain, with a service name only this test uses; the item
    /// is removed at the end. Ignored by default: it writes to the login
    /// keychain. Run: `cargo test --lib keychain_round_trip -- --ignored`.
    #[test]
    #[ignore = "writes to the login keychain"]
    fn keychain_round_trip() {
        let k = Keychain {
            service: format!("dev.branchdesk.test.{}", std::process::id()),
        };
        let a = account("ws_test", "local", "token");
        assert_eq!(k.get(&a).unwrap(), None);
        k.set(&a, "not-a-real-secret").unwrap();
        k.set(&a, "not-a-real-secret-2").unwrap();
        assert_eq!(k.get(&a).unwrap().as_deref(), Some("not-a-real-secret-2"));
        k.delete(&a).unwrap();
        assert_eq!(k.get(&a).unwrap(), None);
        k.delete(&a).unwrap();
    }
}
