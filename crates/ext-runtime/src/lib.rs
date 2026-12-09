//! User-installed content extensions.
//!
//! The binary ships this host only: no content domain, selector or resolver lives in
//! the crate. Extensions are user packages under `%APPDATA%\Kurose\extensions`.

pub mod domain;
pub mod error;
pub mod install;
pub mod manifest;
pub mod sandbox;

pub use domain::{DomainResolver, MirrorState};
pub use error::ExtError;
pub use install::{import_kext, InstalledExtension, MAX_PACKAGE_BYTES};
pub use manifest::{Capability, Language, Manifest, MAX_MANIFEST_BYTES};
pub use sandbox::{require_capability, ScriptHost, ScriptLimits};
