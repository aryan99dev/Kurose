//! Encrypted token storage.
//!
//! On Windows every token file is wrapped with DPAPI (`CryptProtectData`) and can only
//! be read by the same Windows user on the same machine. Other platforms fall back to
//! plain JSON so unit tests and CI can run; the fallback is never used on Windows.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::SyncError;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MalTokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at_unix: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTokens {
    #[serde(default)]
    pub anilist: Option<String>,
    #[serde(default)]
    pub anilist_user_id: Option<u32>,
    #[serde(default)]
    pub anilist_user_name: Option<String>,
    #[serde(default)]
    pub mal: Option<MalTokens>,
}

/// A DPAPI-protected JSON token store. Writes are atomic (temp file + rename).
#[derive(Debug, Clone)]
pub struct TokenStore {
    path: PathBuf,
}

impl TokenStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<Option<StoredTokens>, SyncError> {
        let ciphertext = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(SyncError::TokenStore(e.to_string())),
        };
        let plaintext = unprotect(&ciphertext)?;
        let tokens: StoredTokens = serde_json::from_slice(&plaintext)
            .map_err(|e| SyncError::TokenStore(format!("corrupt token file: {e}")))?;
        Ok(Some(tokens))
    }

    pub fn save(&self, tokens: &StoredTokens) -> Result<(), SyncError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| SyncError::TokenStore(e.to_string()))?;
        }
        let plaintext = serde_json::to_vec(tokens)
            .map_err(|e| SyncError::TokenStore(format!("serialize tokens: {e}")))?;
        let ciphertext = protect(&plaintext)?;
        let temp = self.path.with_extension("tmp");
        std::fs::write(&temp, &ciphertext).map_err(|e| SyncError::TokenStore(e.to_string()))?;
        std::fs::rename(&temp, &self.path).map_err(|e| SyncError::TokenStore(e.to_string()))?;
        Ok(())
    }

    pub fn clear(&self) -> Result<(), SyncError> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(SyncError::TokenStore(e.to_string())),
        }
    }
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    use crate::error::SyncError;

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        }
    }

    pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>, SyncError> {
        let input = blob(plaintext);
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(SyncError::TokenStore(format!(
                "CryptProtectData failed ({})",
                std::io::Error::last_os_error()
            )));
        }
        let bytes = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }
            .to_vec();
        unsafe {
            LocalFree(output.pbData as HLOCAL);
        }
        Ok(bytes)
    }

    pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, SyncError> {
        let input = blob(ciphertext);
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(SyncError::TokenStore(format!(
                "CryptUnprotectData failed ({})",
                std::io::Error::last_os_error()
            )));
        }
        let bytes = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }
            .to_vec();
        unsafe {
            LocalFree(output.pbData as HLOCAL);
        }
        Ok(bytes)
    }
}

#[cfg(not(windows))]
mod platform {
    use crate::error::SyncError;

    pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>, SyncError> {
        Ok(plaintext.to_vec())
    }

    pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, SyncError> {
        Ok(ciphertext.to_vec())
    }
}

pub use platform::{protect, unprotect};

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "kurose-token-{}-{}-{tag}.bin",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn dpapi_round_trip() {
        let plaintext = b"secret-token-value";
        let ciphertext = protect(plaintext).unwrap();
        #[cfg(windows)]
        assert_ne!(ciphertext, plaintext, "DPAPI must encrypt");
        assert_eq!(unprotect(&ciphertext).unwrap(), plaintext);
    }

    #[test]
    fn store_round_trips_and_clears() {
        let path = temp_path("roundtrip");
        let store = TokenStore::new(&path);
        assert!(store.load().unwrap().is_none());
        let tokens = StoredTokens {
            anilist: Some("tok".into()),
            anilist_user_id: Some(7),
            anilist_user_name: Some("kurose".into()),
            mal: Some(MalTokens {
                access_token: "mal".into(),
                refresh_token: Some("refresh".into()),
                expires_at_unix: Some(123),
            }),
        };
        store.save(&tokens).unwrap();
        assert_eq!(store.load().unwrap(), Some(tokens));
        store.clear().unwrap();
        assert!(store.load().unwrap().is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn corrupt_file_is_reported() {
        let path = temp_path("corrupt");
        std::fs::write(&path, b"not encrypted json").unwrap();
        let store = TokenStore::new(&path);
        assert!(store.load().is_err());
        let _ = std::fs::remove_file(&path);
    }
}
