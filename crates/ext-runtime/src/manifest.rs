use serde::{Deserialize, Serialize};

use crate::error::ExtError;

pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
pub const SUPPORTED_API_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Rhai,
    Wasm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Capability {
    Search,
    Details,
    Episodes,
    Chapters,
    Pages,
    Sources,
    Http,
}

impl Capability {
    pub fn label(self) -> &'static str {
        match self {
            Capability::Search => "search",
            Capability::Details => "details",
            Capability::Episodes => "episodes",
            Capability::Chapters => "chapters",
            Capability::Pages => "pages",
            Capability::Sources => "sources",
            Capability::Http => "http",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    pub entrypoint: String,
    pub language: Language,
    pub capabilities: Vec<Capability>,
    pub base_domain: String,
    #[serde(default)]
    pub mirror_domains: Vec<String>,
    #[serde(default)]
    pub webview_fallback: bool,
    #[serde(default)]
    pub notes: Option<String>,
}

impl Manifest {
    pub fn parse(json: &str) -> Result<Self, ExtError> {
        if json.len() > MAX_MANIFEST_BYTES {
            return Err(ExtError::ManifestTooLarge {
                actual: json.len(),
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let manifest: Manifest = serde_json::from_str(json)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), ExtError> {
        if !is_valid_id(&self.id) {
            return Err(ExtError::InvalidField {
                field: "id",
                reason: "use 1..=64 ASCII letters, digits, '-', '_' or '.' without path separators"
                    .into(),
            });
        }
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return Err(ExtError::InvalidField {
                field: "name",
                reason: "must be 1..=80 characters".into(),
            });
        }
        if !is_valid_version(&self.version) {
            return Err(ExtError::InvalidField {
                field: "version",
                reason: "expected MAJOR[.MINOR[.PATCH]] numeric version".into(),
            });
        }
        if self.api_version != SUPPORTED_API_VERSION {
            return Err(ExtError::UnsupportedApiVersion(self.api_version));
        }
        if self.capabilities.is_empty() {
            return Err(ExtError::NoCapabilities);
        }
        let mut seen = std::collections::BTreeSet::new();
        for capability in &self.capabilities {
            if !seen.insert(*capability) {
                return Err(ExtError::InvalidField {
                    field: "capabilities",
                    reason: format!("duplicate capability {}", capability.label()),
                });
            }
        }
        if !is_safe_relative_path(&self.entrypoint) {
            return Err(ExtError::InvalidField {
                field: "entrypoint",
                reason: "must be a relative path without '..'".into(),
            });
        }
        let expected_ext = match self.language {
            Language::Rhai => ".rhai",
            Language::Wasm => ".wasm",
        };
        if !self.entrypoint.ends_with(expected_ext) {
            return Err(ExtError::InvalidField {
                field: "entrypoint",
                reason: format!("must end with {expected_ext} for the declared language"),
            });
        }
        validate_domain(&self.base_domain)?;
        for mirror in &self.mirror_domains {
            validate_domain(mirror)?;
        }
        if let Some(notes) = &self.notes {
            if notes.len() > 2000 {
                return Err(ExtError::InvalidField {
                    field: "notes",
                    reason: "must be at most 2000 characters".into(),
                });
            }
        }
        Ok(())
    }

    pub fn caps(&self) -> &[Capability] {
        &self.capabilities
    }

    pub fn requires(&self, capability: Capability) -> bool {
        self.capabilities.contains(&capability)
    }
}

/// Accept either a bare host (`example.com`) or an https URL. Returns the host.
pub fn validate_domain(value: &str) -> Result<String, ExtError> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 253 {
        return Err(ExtError::InvalidField {
            field: "base_domain",
            reason: "must be a non-empty host or https URL".into(),
        });
    }
    let host = if let Some((scheme, rest)) = trimmed.split_once("://") {
        if !scheme.eq_ignore_ascii_case("https") {
            return Err(ExtError::InvalidField {
                field: "base_domain",
                reason: "only https is allowed".into(),
            });
        }
        rest.split(['/', '?', '#']).next().unwrap_or("")
    } else {
        trimmed
    };
    let host = host.split(':').next().unwrap_or("");
    if host.is_empty() || host.len() > 253 || !is_valid_host(host) {
        return Err(ExtError::InvalidField {
            field: "base_domain",
            reason: format!("invalid host {host:?}"),
        });
    }
    Ok(host.to_ascii_lowercase())
}

fn is_valid_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    if labels.last().map(|tld| tld.len() < 2).unwrap_or(true) {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

fn is_valid_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 64 {
        return false;
    }
    if id.starts_with(['.', '-', '_']) || id.ends_with(['.', '-', '_']) {
        return false;
    }
    if id.contains("..") || id.contains(['/', '\\']) {
        return false;
    }
    id.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn is_valid_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return false;
    }
    parts
        .iter()
        .all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.contains('\\') || path.starts_with('/') {
        return false;
    }
    path.split('/').all(|part| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && !part.contains(':')
            && !part.contains('\0')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn valid_json() -> String {
        r#"{
            "id": "dev.example.extension",
            "name": "Example",
            "version": "1.2.0",
            "api_version": 1,
            "entrypoint": "index.rhai",
            "language": "rhai",
            "capabilities": ["search", "details", "http"],
            "base_domain": "https://example.com",
            "mirror_domains": ["https://mirror.example.net"]
        }"#
        .to_string()
    }

    #[test]
    fn valid_manifest_parses() {
        let m = Manifest::parse(&valid_json()).unwrap();
        assert_eq!(m.id, "dev.example.extension");
        assert_eq!(m.capabilities.len(), 3);
        assert!(m.requires(Capability::Http));
        assert!(!m.requires(Capability::Sources));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let json = valid_json().replace("\"name\"", "\"privileged\": true, \"name\"");
        assert!(Manifest::parse(&json).is_err());
    }

    #[test]
    fn invalid_ids_rejected() {
        let mut ids = vec!["../evil", "a/b", ".hidden", "trailing."];
        let long = "x".repeat(65);
        ids.push(long.as_str());
        for id in ids {
            let json = valid_json().replace("dev.example.extension", id);
            assert!(Manifest::parse(&json).is_err(), "accepted {id}");
        }
    }

    #[test]
    fn entrypoint_must_match_language() {
        let json = valid_json().replace("index.rhai", "index.wasm");
        assert!(Manifest::parse(&json).is_err());
        let json = valid_json().replace("index.rhai", "../index.rhai");
        assert!(Manifest::parse(&json).is_err());
    }

    #[test]
    fn insecure_domains_rejected() {
        let json = valid_json().replace("https://example.com", "http://example.com");
        assert!(Manifest::parse(&json).is_err());
        let json = valid_json().replace("https://example.com", "localhost");
        assert!(Manifest::parse(&json).is_err());
        assert_eq!(validate_domain("example.com").unwrap(), "example.com");
        assert_eq!(
            validate_domain("https://EXAMPLE.com/path").unwrap(),
            "example.com"
        );
    }

    #[test]
    fn no_capabilities_rejected() {
        let json = valid_json().replace(r#"["search", "details", "http"]"#, "[]");
        assert!(Manifest::parse(&json).is_err());
    }

    #[test]
    fn api_version_must_match() {
        let json = valid_json().replace("\"api_version\": 1", "\"api_version\": 2");
        assert!(matches!(
            Manifest::parse(&json),
            Err(ExtError::UnsupportedApiVersion(2))
        ));
    }

    #[test]
    fn oversize_manifest_rejected() {
        let mut json = valid_json();
        json.push_str(&" ".repeat(MAX_MANIFEST_BYTES));
        assert!(matches!(
            Manifest::parse(&json),
            Err(ExtError::ManifestTooLarge { .. })
        ));
    }
}
