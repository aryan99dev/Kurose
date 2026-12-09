use std::path::{Path, PathBuf};

use crate::error::CoreError;

/// Resolved per-user directories for Kurose.
///
/// Windows: `%APPDATA%\Kurose`. Elsewhere (tests/CI): `$XDG_CONFIG_HOME/kurose` or
/// `$HOME/.config/kurose`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    root: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self, CoreError> {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            return Ok(Self {
                root: PathBuf::from(appdata).join("Kurose"),
            });
        }
        if let Some(config) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return Ok(Self {
                root: PathBuf::from(config).join("kurose"),
            });
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return Ok(Self {
                root: PathBuf::from(home).join(".config").join("kurose"),
            });
        }
        Err(CoreError::AppDir(
            "set APPDATA (Windows) or HOME to a user directory",
        ))
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn cache_db(&self) -> PathBuf {
        self.root.join("cache.db")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn extensions_dir(&self) -> PathBuf {
        self.root.join("extensions")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.root.join("downloads")
    }

    /// Create the directory tree. Idempotent.
    pub fn ensure(&self) -> Result<(), CoreError> {
        for dir in [self.root.clone(), self.extensions_dir(), self.logs_dir()] {
            std::fs::create_dir_all(&dir)
                .map_err(|e| CoreError::io(dir.display().to_string(), e))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_under_root() {
        let paths = AppPaths::at("/tmp/kurose-test");
        assert_eq!(paths.cache_db(), PathBuf::from("/tmp/kurose-test/cache.db"));
        assert!(paths.extensions_dir().ends_with("extensions"));
        assert_eq!(
            paths.settings_file(),
            PathBuf::from("/tmp/kurose-test/settings.json")
        );
    }
}
