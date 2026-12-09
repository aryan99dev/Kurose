use serde_json::Value;

use crate::error::ExtError;
use crate::manifest::{Capability, Manifest};

pub const MAX_HTTP_TIMEOUT_MS: u64 = 10_000;
pub const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_OPERATIONS: u64 = 5_000_000;
pub const MAX_CALL_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptLimits {
    pub max_operations: u64,
    pub max_call_depth: usize,
    pub http_timeout_ms: u64,
    pub max_response_bytes: usize,
}

impl Default for ScriptLimits {
    fn default() -> Self {
        Self {
            max_operations: MAX_OPERATIONS,
            max_call_depth: MAX_CALL_DEPTH,
            http_timeout_ms: MAX_HTTP_TIMEOUT_MS,
            max_response_bytes: MAX_RESPONSE_BYTES,
        }
    }
}

impl ScriptLimits {
    pub fn validate(&self) -> Result<(), ExtError> {
        if self.max_operations == 0 {
            return Err(ExtError::ScriptLimit("operations"));
        }
        if self.max_call_depth == 0 || self.max_call_depth > 256 {
            return Err(ExtError::ScriptLimit("call depth"));
        }
        if self.http_timeout_ms == 0 || self.http_timeout_ms > 60_000 {
            return Err(ExtError::ScriptLimit("http timeout"));
        }
        if self.max_response_bytes == 0 || self.max_response_bytes > 64 * 1024 * 1024 {
            return Err(ExtError::ScriptLimit("response size"));
        }
        Ok(())
    }
}

/// A script engine (Rhai, WASM, WebView2 shim) that the host drives. Implementations
/// must enforce [`ScriptLimits`] and must not expose filesystem or process access.
pub trait ScriptHost: Send + Sync {
    fn invoke(
        &self,
        extension_id: &str,
        entrypoint: &str,
        capability: Capability,
        input: &Value,
    ) -> Result<Value, ExtError>;
}

pub fn require_capability(manifest: &Manifest, capability: Capability) -> Result<(), ExtError> {
    if manifest.capabilities.contains(&capability) {
        Ok(())
    } else {
        Err(ExtError::MissingCapability(
            manifest.id.clone(),
            capability.label(),
        ))
    }
}

/// Reject oversized script output before it is parsed by the app.
pub fn validate_output(bytes: usize, limits: ScriptLimits) -> Result<(), ExtError> {
    if bytes > limits.max_response_bytes {
        return Err(ExtError::ScriptLimit("response size"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    fn manifest() -> Manifest {
        Manifest::parse(
            r#"{
                "id": "dev.example.ext",
                "name": "Example",
                "version": "1.0.0",
                "api_version": 1,
                "entrypoint": "index.rhai",
                "language": "rhai",
                "capabilities": ["search", "http"],
                "base_domain": "example.com"
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn capabilities_are_enforced() {
        let m = manifest();
        assert!(require_capability(&m, Capability::Search).is_ok());
        assert!(matches!(
            require_capability(&m, Capability::Sources),
            Err(ExtError::MissingCapability(_, "sources"))
        ));
    }

    #[test]
    fn default_limits_are_sane() {
        ScriptLimits::default().validate().unwrap();
        assert!(ScriptLimits {
            max_operations: 0,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(ScriptLimits {
            http_timeout_ms: 120_000,
            ..Default::default()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn output_size_is_capped() {
        let limits = ScriptLimits::default();
        assert!(validate_output(1024, limits).is_ok());
        assert!(validate_output(limits.max_response_bytes + 1, limits).is_err());
    }
}
