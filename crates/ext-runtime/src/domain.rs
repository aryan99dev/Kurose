use crate::error::ExtError;
use crate::manifest::{validate_domain, Manifest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorState {
    Unknown,
    Healthy,
    Degraded { until_ms: i64, failures: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainEntry {
    pub host: String,
    pub is_base: bool,
    pub state: MirrorState,
}

/// Resolves the host to use: user override, then manifest base, then mirrors.
///
/// A failed mirror is skipped until its exponential backoff expires; the base and the
/// user override are always attempted because there is nowhere better to go.
#[derive(Debug, Clone)]
pub struct DomainResolver {
    override_host: Option<String>,
    entries: Vec<DomainEntry>,
}

impl DomainResolver {
    pub fn new(
        manifest: &Manifest,
        override_domain: Option<&str>,
        _now_ms: i64,
    ) -> Result<Self, ExtError> {
        let override_host = match override_domain.map(str::trim).filter(|s| !s.is_empty()) {
            Some(value) => Some(validate_domain(value)?.to_string()),
            None => None,
        };
        let base = validate_domain(&manifest.base_domain)?;
        let mut entries = vec![DomainEntry {
            host: base,
            is_base: true,
            state: MirrorState::Healthy,
        }];
        for mirror in &manifest.mirror_domains {
            let host = validate_domain(mirror)?;
            if host == entries[0].host || entries.iter().any(|e| e.host == host) {
                continue;
            }
            entries.push(DomainEntry {
                host,
                is_base: false,
                state: MirrorState::Unknown,
            });
        }
        Ok(Self {
            override_host,
            entries,
        })
    }

    pub fn override_host(&self) -> Option<&str> {
        self.override_host.as_deref()
    }

    pub fn entries(&self) -> &[DomainEntry] {
        &self.entries
    }

    /// Ordered candidate hosts for this request. Degraded mirrors are omitted until
    /// their backoff elapses.
    pub fn candidates(&self, now_ms: i64) -> Vec<String> {
        let mut out = Vec::with_capacity(self.entries.len() + 1);
        if let Some(host) = &self.override_host {
            out.push(host.clone());
        }
        for entry in &self.entries {
            let usable = match entry.state {
                MirrorState::Degraded { until_ms, .. } => now_ms >= until_ms,
                _ => true,
            };
            if (entry.is_base || usable) && !out.contains(&entry.host) {
                out.push(entry.host.clone());
            }
        }
        out
    }

    /// Full https URL for a relative path on the best current host.
    pub fn resolve_url(&self, path: &str, now_ms: i64) -> Option<String> {
        let host = self.candidates(now_ms).into_iter().next()?;
        Some(format!("https://{host}/{}", path.trim_start_matches('/')))
    }

    /// Record a failure. Returns the backoff in milliseconds (capped at 5 minutes).
    pub fn mark_failure(&mut self, host: &str, now_ms: i64) -> Option<i64> {
        let entry = self.entries.iter_mut().find(|e| e.host == host)?;
        let failures = match entry.state {
            MirrorState::Degraded { failures, .. } => failures + 1,
            _ => 1,
        };
        let backoff_ms = (1i64 << failures.min(8)).min(300) * 1000;
        entry.state = MirrorState::Degraded {
            until_ms: now_ms + backoff_ms,
            failures,
        };
        Some(backoff_ms)
    }

    pub fn mark_success(&mut self, host: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.host == host) {
            entry.state = MirrorState::Healthy;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    fn manifest_json() -> String {
        r#"{
            "id": "dev.example.ext",
            "name": "Example",
            "version": "1.0.0",
            "api_version": 1,
            "entrypoint": "index.rhai",
            "language": "rhai",
            "capabilities": ["search"],
            "base_domain": "base.example.com",
            "mirror_domains": ["https://mirror1.example.net", "https://mirror2.example.org"]
        }"#
        .to_string()
    }

    #[test]
    fn ordering_is_override_base_mirrors() {
        let m = Manifest::parse(&manifest_json()).unwrap();
        let r = DomainResolver::new(&m, Some("https://custom.example.io"), 0).unwrap();
        assert_eq!(
            r.candidates(0),
            vec![
                "custom.example.io",
                "base.example.com",
                "mirror1.example.net",
                "mirror2.example.org"
            ]
        );
    }

    #[test]
    fn override_is_optional_and_validated() {
        let m = Manifest::parse(&manifest_json()).unwrap();
        let r = DomainResolver::new(&m, None, 0).unwrap();
        assert_eq!(r.candidates(0)[0], "base.example.com");
        assert!(DomainResolver::new(&m, Some("http://insecure.test"), 0).is_err());
    }

    #[test]
    fn failed_mirror_backs_off_then_returns() {
        let m = Manifest::parse(&manifest_json()).unwrap();
        let mut r = DomainResolver::new(&m, None, 0).unwrap();
        let backoff = r.mark_failure("mirror1.example.net", 10_000).unwrap();
        assert!(backoff >= 2_000);
        let now = r.candidates(10_100);
        assert!(!now.contains(&"mirror1.example.net".to_string()));
        assert!(now.contains(&"mirror2.example.org".to_string()));
        let later = r.candidates(10_000 + backoff + 1);
        assert!(later.contains(&"mirror1.example.net".to_string()));

        // Success clears the degradation.
        r.mark_success("mirror1.example.net");
        assert!(r
            .candidates(10_100)
            .contains(&"mirror1.example.net".to_string()));
    }

    #[test]
    fn base_is_never_skipped() {
        let m = Manifest::parse(&manifest_json()).unwrap();
        let mut r = DomainResolver::new(&m, None, 0).unwrap();
        r.mark_failure("base.example.com", 0).unwrap();
        assert!(r.candidates(1).contains(&"base.example.com".to_string()));
    }

    #[test]
    fn duplicates_are_dropped() {
        let json = manifest_json().replace(
            "\"mirror_domains\": [",
            "\"mirror_domains\": [\"base.example.com\", ",
        );
        let m = Manifest::parse(&json).unwrap();
        let r = DomainResolver::new(&m, None, 0).unwrap();
        assert_eq!(
            r.candidates(0)
                .iter()
                .filter(|h| *h == "base.example.com")
                .count(),
            1
        );
    }

    #[test]
    fn resolve_url_uses_best_host() {
        let m = Manifest::parse(&manifest_json()).unwrap();
        let r = DomainResolver::new(&m, None, 0).unwrap();
        assert_eq!(
            r.resolve_url("/search?q=x", 0).unwrap(),
            "https://base.example.com/search?q=x"
        );
    }
}
