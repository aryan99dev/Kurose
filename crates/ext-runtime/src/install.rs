use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use crate::error::ExtError;
use crate::manifest::{Manifest, MAX_MANIFEST_BYTES};

pub const MAX_PACKAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 256;
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct InstalledExtension {
    pub id: String,
    pub path: PathBuf,
    pub manifest: Manifest,
}

/// Import a user-supplied `.kext` zip. Nothing is written outside `dest_root`, the
/// package cannot contain symlinks or traversal paths, and an existing id is never
/// silently overwritten.
pub fn import_kext(package: &[u8], dest_root: &Path) -> Result<InstalledExtension, ExtError> {
    if package.len() > MAX_PACKAGE_BYTES {
        return Err(ExtError::PackageTooLarge(MAX_PACKAGE_BYTES));
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(package))
        .map_err(|e| ExtError::InvalidArchive(e.to_string()))?;
    if archive.len() > MAX_ENTRIES {
        return Err(ExtError::TooManyEntries(MAX_ENTRIES));
    }

    let manifest = read_manifest(&mut archive)?;
    manifest.validate()?;

    let destination = dest_root.join(&manifest.id);
    if destination.exists() {
        return Err(ExtError::AlreadyInstalled(manifest.id.clone()));
    }

    std::fs::create_dir_all(dest_root)
        .map_err(|e| ExtError::io(dest_root.display().to_string(), e))?;
    let temp = dest_root.join(format!(
        ".import-{}-{}-{}",
        manifest.id,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir(&temp).map_err(|e| ExtError::io(temp.display().to_string(), e))?;

    let result = extract_all(&mut archive, &temp, &manifest);
    match result {
        Ok(()) => match std::fs::rename(&temp, &destination) {
            Ok(()) => Ok(InstalledExtension {
                id: manifest.id.clone(),
                path: destination,
                manifest,
            }),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&temp);
                Err(ExtError::io(destination.display().to_string(), e))
            }
        },
        Err(e) => {
            let _ = std::fs::remove_dir_all(&temp);
            Err(e)
        }
    }
}

fn read_manifest<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> Result<Manifest, ExtError> {
    let mut file = archive
        .by_name("manifest.json")
        .map_err(|_| ExtError::MissingManifest)?;
    if file.size() as usize > MAX_MANIFEST_BYTES {
        return Err(ExtError::ManifestTooLarge {
            actual: file.size() as usize,
            limit: MAX_MANIFEST_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(file.size().min(MAX_MANIFEST_BYTES as u64) as usize);
    file.by_ref()
        .take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| ExtError::io("manifest.json", e))?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(ExtError::ManifestTooLarge {
            actual: bytes.len(),
            limit: MAX_MANIFEST_BYTES,
        });
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| ExtError::InvalidArchive("manifest.json is not UTF-8".into()))?;
    Manifest::parse(&text)
}

fn extract_all<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    root: &Path,
    manifest: &Manifest,
) -> Result<(), ExtError> {
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| ExtError::InvalidArchive(e.to_string()))?;
        let raw_name = entry.name().to_string();
        let name = raw_name.trim_end_matches('/').to_string();
        if name.is_empty() {
            continue;
        }
        validate_entry_name(&name)?;

        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170_000 == 0o120_000 {
                return Err(ExtError::UnsafeEntry {
                    path: name,
                    reason: "symlinks are not allowed",
                });
            }
        }
        if entry.is_dir() {
            let dir = root.join(Path::new(&name));
            std::fs::create_dir_all(&dir)
                .map_err(|e| ExtError::io(dir.display().to_string(), e))?;
            continue;
        }
        if entry.size() > MAX_FILE_BYTES {
            return Err(ExtError::EntryTooLarge(name));
        }

        let path = root.join(Path::new(&name));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| ExtError::io(parent.display().to_string(), e))?;
        }
        let mut out = Vec::with_capacity(entry.size().min(MAX_FILE_BYTES) as usize);
        entry
            .by_ref()
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut out)
            .map_err(|e| ExtError::io(name.clone(), e))?;
        if out.len() as u64 > MAX_FILE_BYTES {
            return Err(ExtError::EntryTooLarge(name));
        }
        std::fs::write(&path, &out).map_err(|e| ExtError::io(path.display().to_string(), e))?;
    }

    let entrypoint = root.join(Path::new(&manifest.entrypoint));
    if !entrypoint.is_file() {
        return Err(ExtError::InvalidArchive(format!(
            "entrypoint {} is missing",
            manifest.entrypoint
        )));
    }
    Ok(())
}

fn validate_entry_name(name: &str) -> Result<(), ExtError> {
    if name.starts_with('/') || name.starts_with('\\') || name.contains('\\') || name.contains(':')
    {
        return Err(ExtError::UnsafeEntry {
            path: name.to_string(),
            reason: "absolute or non-portable path",
        });
    }
    for part in name.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(ExtError::UnsafeEntry {
                path: name.to_string(),
                reason: "path traversal",
            });
        }
        if part.contains('\0') {
            return Err(ExtError::UnsafeEntry {
                path: name.to_string(),
                reason: "nul byte in path",
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn build_zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            for (name, content) in files {
                writer
                    .start_file(*name, SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(content.as_bytes()).unwrap();
            }
            writer.finish().unwrap();
        }
        buffer.into_inner()
    }

    fn manifest(extra: &str) -> String {
        format!(
            r#"{{
                "id": "dev.example.kext",
                "name": "Example",
                "version": "1.0.0",
                "api_version": 1,
                "entrypoint": "index.rhai",
                "language": "rhai",
                "capabilities": ["search"],
                "base_domain": "example.com"
                {extra}
            }}"#
        )
    }

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kurose-ext-test-{}-{}-{tag}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn valid_package_installs() {
        let root = temp_root("ok");
        let pkg = build_zip(&[
            ("manifest.json", &manifest("")),
            ("index.rhai", "fn search(q) { [] }"),
            ("assets/icon.txt", "x"),
        ]);
        let installed = import_kext(&pkg, &root).unwrap();
        assert_eq!(installed.id, "dev.example.kext");
        assert!(installed.path.join("index.rhai").is_file());
        assert!(installed.path.join("assets/icon.txt").is_file());
        assert!(matches!(
            import_kext(&pkg, &root),
            Err(ExtError::AlreadyInstalled(_))
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn traversal_entries_are_rejected() {
        let root = temp_root("traversal");
        let pkg = build_zip(&[
            ("manifest.json", &manifest("")),
            ("index.rhai", "x"),
            ("../escape.txt", "boom"),
        ]);
        assert!(matches!(
            import_kext(&pkg, &root),
            Err(ExtError::UnsafeEntry { .. })
        ));
        assert!(!root.parent().unwrap().join("escape.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn absolute_entries_are_rejected() {
        let root = temp_root("absolute");
        let pkg = build_zip(&[
            ("manifest.json", &manifest("")),
            ("index.rhai", "x"),
            ("/etc/passwd", "nope"),
        ]);
        assert!(matches!(
            import_kext(&pkg, &root),
            Err(ExtError::UnsafeEntry { .. })
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_manifest_rejected() {
        let root = temp_root("nomanifest");
        let pkg = build_zip(&[("index.rhai", "x")]);
        assert!(matches!(
            import_kext(&pkg, &root),
            Err(ExtError::MissingManifest)
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_entrypoint_rejected() {
        let root = temp_root("noentry");
        let pkg = build_zip(&[("manifest.json", &manifest(""))]);
        assert!(matches!(
            import_kext(&pkg, &root),
            Err(ExtError::InvalidArchive(_))
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fake_zip_rejected() {
        let root = temp_root("fake");
        assert!(matches!(
            import_kext(b"not a zip", &root),
            Err(ExtError::InvalidArchive(_))
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn windows_drive_path_rejected() {
        assert!(validate_entry_name("C:/Windows/System32").is_err());
        assert!(validate_entry_name("a/../../b").is_err());
        assert!(validate_entry_name("a/b.txt").is_ok());
    }
}
