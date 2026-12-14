//! Package manifest structures

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Package manifest (stored in .kpkg and in database)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,                    // "kpkg.v1"
    pub name: String,
    pub version: String,
    pub architecture: String,
    pub summary: String,
    pub description: String,
    pub maintainer: String,
    pub license: String,
    pub depends: Vec<Dependency>,
    pub provides: Vec<String>,
    pub conflicts: Vec<String>,
    pub recommends: Vec<String>,
    pub installed_size: u64,
    pub download_size: u64,
    pub content_hash: String,              // sha256:hex
    pub build_timestamp: Option<i64>,
    pub build_host: Option<String>,
    pub model: Option<ModelInfo>,
    pub ai_runtime: Option<AiRuntimeInfo>,
    pub hooks: HashMap<String, String>,
    pub signatures: Signatures,
}

/// Dependency specification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dependency {
    pub name: String,
    pub version: Option<String>,           // Version constraint (e.g., ">= 1.2.0")
    pub architecture: Option<String>,
}

impl Dependency {
    pub fn parse(s: &str) -> Result<Self, String> {
        // Parse "pkg >= 1.0" or just "pkg"
        let parts: Vec<&str> = s.split_whitespace().collect();
        match parts.len() {
            1 => Ok(Self {
                name: parts[0].to_string(),
                version: None,
                architecture: None,
            }),
            3 => Ok(Self {
                name: parts[0].to_string(),
                version: Some(format!("{} {}", parts[1], parts[2])),
                architecture: None,
            }),
            _ => Err(format!("Invalid dependency format: {}", s)),
        }
    }

    pub fn matches(&self, installed_version: &str) -> bool {
        if let Some(constraint) = &self.version {
            // Simplified version matching - real impl would use semver
            version_check(installed_version, constraint)
        } else {
            true
        }
    }
}

/// Model information (for AI model packages)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub format: String,                    // "gguf", "onnx", "safetensors"
    pub quantization: String,              // "Q4_K_M", "fp16", "int8"
    pub context_length: u32,
    pub target_device: String,             // "npu", "gpu", "cpu"
    pub memory_requirement_mb: u64,
    pub parameter_count: Option<String>,   // "3B", "7B", etc.
    pub model_family: Option<String>,      // "llama", "mistral", etc.
    pub tokenizer: Option<String>,
}

/// AI runtime configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiRuntimeInfo {
    pub backend: String,                   // "llama.cpp", "onnxruntime", "tensorrt"
    pub compute_profile: String,           // "npu-preferred", "gpu-only", "cpu-fallback"
    pub env: HashMap<String, String>,
    pub runtime_options: HashMap<String, serde_json::Value>,
}

/// Package signatures
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Signatures {
    pub manifest: String,                  // Ed25519 signature (base64)
    pub payload: String,
    pub signer: String,                    // Key ID
    pub timestamp: i64,
}

/// Installed package record (database)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPackage {
    pub manifest: Manifest,
    pub mount_id: i32,
    pub active: bool,
    pub install_date: i64,
    pub auto_installed: bool,
    pub explicit_install: bool,
}

/// Version constraint checking (simplified)
fn version_check(installed: &str, constraint: &str) -> bool {
    // Format: ">= 1.2.0", "== 1.0", "< 2.0", etc.
    let parts: Vec<&str> = constraint.split_whitespace().collect();
    if parts.len() != 2 {
        return false;
    }

    let op = parts[0];
    let required = parts[1];

    // Simplified semver comparison
    let cmp = compare_versions(installed, required);
    match op {
        "==" | "=" => cmp == 0,
        "!=" => cmp != 0,
        ">" => cmp > 0,
        ">=" => cmp >= 0,
        "<" => cmp < 0,
        "<=" => cmp <= 0,
        "~" => cmp >= 0 && cmp < 1,  // ~1.2.0 means >=1.2.0 <1.3.0
        "^" => cmp >= 0 && cmp < 2,  // ^1.2.0 means >=1.2.0 <2.0.0
        _ => false,
    }
}

fn compare_versions(a: &str, b: &str) -> i32 {
    // Very simplified - real implementation would use semver crate
    let a_parts: Vec<u32> = a.split('.').filter_map(|s| s.parse().ok()).collect();
    let b_parts: Vec<u32> = b.split('.').filter_map(|s| s.parse().ok()).collect();

    for i in 0..a_parts.len().max(b_parts.len()) {
        let a_val = a_parts.get(i).copied().unwrap_or(0);
        let b_val = b_parts.get(i).copied().unwrap_or(0);
        if a_val != b_val {
            return if a_val > b_val { 1 } else { -1 };
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_compare() {
        assert_eq!(compare_versions("1.2.3", "1.2.3"), 0);
        assert_eq!(compare_versions("1.2.4", "1.2.3"), 1);
        assert_eq!(compare_versions("1.2.2", "1.2.3"), -1);
        assert_eq!(compare_versions("2.0.0", "1.9.9"), 1);
    }

    #[test]
    fn test_version_check() {
        assert!(version_check("1.2.3", ">= 1.2.0"));
        assert!(!version_check("1.1.9", ">= 1.2.0"));
        assert!(version_check("1.2.3", "== 1.2.3"));
        assert!(version_check("1.2.3", "~ 1.2.0"));
        assert!(!version_check("1.3.0", "~ 1.2.0"));
    }
}