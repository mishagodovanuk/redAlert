use keyring::v1::Entry;
use osint_engine::{LibraryError, Secret, SecretStore};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

/// Service name in the keychain.
const SERVICE: &str = "OSINT Graph";

/// Credential Manager (Windows), Keychain (macOS) or Secret Service (Linux).
#[derive(Debug)]
pub struct Keychain(());

fn failed(e: &keyring::Error) -> LibraryError {
    // Some variants contain the secret data, so only keep the variant name.
    let what = match e {
        keyring::Error::TooLong(..) => "the key is too long for the keychain",
        keyring::Error::NoStorageAccess(_) => "the keychain is locked",
        _ => "the keychain failed",
    };
    LibraryError::Storage(what.into())
}

fn entry(credential: &str) -> Result<Entry, LibraryError> {
    Entry::new(SERVICE, credential).map_err(|e| failed(&e))
}

impl Keychain {
    /// System keychain, if there is a working one.
    #[must_use]
    pub fn open() -> Option<Self> {
        // Reading a missing key tells whether the service responds.
        let answer = Entry::new(SERVICE, "none").and_then(|e| e.get_password());
        matches!(answer, Ok(_) | Err(keyring::Error::NoEntry)).then_some(Self(()))
    }
}

impl SecretStore for Keychain {
    fn get(&self, credential: &str) -> Result<Option<Secret>, LibraryError> {
        match entry(credential)?.get_password() {
            Ok(s) => Ok(Some(Secret::new(s))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(&e)),
        }
    }

    fn set(&self, credential: &str, secret: &Secret) -> Result<(), LibraryError> {
        entry(credential)?
            .set_password(secret.reveal())
            .map_err(|e| failed(&e))
    }

    fn delete(&self, credential: &str) -> Result<(), LibraryError> {
        match entry(credential)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(failed(&e)),
        }
    }

    fn is_lasting(&self) -> bool {
        true
    }
}

/// In-memory store for systems without a keychain and for tests.
#[derive(Debug, Default)]
pub struct SessionKeys(Mutex<HashMap<String, Secret>>);

impl SecretStore for SessionKeys {
    fn get(&self, credential: &str) -> Result<Option<Secret>, LibraryError> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(credential)
            .cloned())
    }

    fn set(&self, credential: &str, secret: &Secret) -> Result<(), LibraryError> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(credential.to_owned(), secret.clone());
        Ok(())
    }

    fn delete(&self, credential: &str) -> Result<(), LibraryError> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(credential);
        Ok(())
    }

    fn is_lasting(&self) -> bool {
        false
    }
}

/// Keychain, or memory if there is none or `session` is set.
#[must_use]
pub fn keys(session: bool) -> Arc<dyn SecretStore> {
    match Some(()).filter(|()| !session).and_then(|()| Keychain::open()) {
        Some(k) => Arc::new(k),
        None => Arc::new(SessionKeys::default()),
    }
}
