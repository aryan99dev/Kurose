//! GPU capability probe for the native shell.
//!
//! The window itself is created by `eframe` with its `wgpu` backend (DX12 or Vulkan on
//! Windows). This module owns the adapter query so the app can report the selected GPU
//! and fall back to software rendering deterministically.

use wgpu::{Backends, Instance, InstanceDescriptor};

use crate::error::UiError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuAdapter {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
}

impl GpuAdapter {
    pub fn is_software(&self) -> bool {
        self.device_type.eq_ignore_ascii_case("cpu")
    }

    pub fn summary(&self) -> String {
        format!("{} ({}, {})", self.name, self.backend, self.device_type)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuStatus {
    pub adapters: Vec<GpuAdapter>,
    /// Adapter the renderer should prefer.
    pub preferred: Option<GpuAdapter>,
}

impl GpuStatus {
    pub fn has_hardware(&self) -> bool {
        self.adapters.iter().any(|adapter| !adapter.is_software())
    }
}

/// Enumerate adapters without creating a surface. Safe to call before the window.
pub fn probe() -> Result<GpuStatus, UiError> {
    let instance = Instance::new(&InstanceDescriptor {
        backends: Backends::DX12 | Backends::VULKAN | Backends::GL,
        ..Default::default()
    });
    let mut adapters: Vec<GpuAdapter> = instance
        .enumerate_adapters(Backends::all())
        .into_iter()
        .map(|adapter| {
            let info = adapter.get_info();
            GpuAdapter {
                name: info.name,
                backend: format!("{:?}", info.backend),
                device_type: format!("{:?}", info.device_type),
                driver: info.driver,
            }
        })
        .collect();
    if adapters.is_empty() {
        return Err(UiError::NoGpuAdapter);
    }
    adapters.sort_by_key(|adapter| adapter.is_software());
    let preferred = adapters.iter().find(|a| !a.is_software()).cloned();
    Ok(GpuStatus {
        adapters,
        preferred,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_detection() {
        let adapter = GpuAdapter {
            name: "WARP".into(),
            backend: "Dx12".into(),
            device_type: "Cpu".into(),
            driver: String::new(),
        };
        assert!(adapter.is_software());
        assert!(adapter.summary().contains("WARP"));
    }
}
