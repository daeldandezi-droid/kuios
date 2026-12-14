//! Configuration management

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use dirs;
use crate::error::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub repos: Vec<RepoConfig>,
    pub paths: PathsConfig,
    pub ai: AiConfig,
    pub pkgfs: PkgfsConfig,
    pub network: NetworkConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoConfig {
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub priority: i32,
    pub verify_signatures: bool,
    pub public_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathsConfig {
    pub cas_root: PathBuf,
    pub pkg_root: PathBuf,
    pub overlay_upper: PathBuf,
    pub overlay_work: PathBuf,
    pub db_path: PathBuf,
    pub model_cache: PathBuf,
    pub log_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConfig {
    pub enabled: bool,
    pub default_backend: String,
    pub npu_device: Option<String>,
    pub max_concurrent_models: usize,
    pub model_memory_limit_mb: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkgfsConfig {
    pub mount_point: PathBuf,
    pub merge_root: PathBuf,
    pub enable_overlay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkConfig {
    pub timeout_seconds: u64,
    pub max_retries: u32,
    pub proxy: Option<String>,
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/root"));
        let kui_dir = home.join(".kui");

        Self {
            repos: vec![
                RepoConfig {
                    name: "kuios-core".to_string(),
                    url: "https://repo.kuios.org/core".to_string(),
                    enabled: true,
                    priority: 10,
                    verify_signatures: true,
                    public_key: None,
                },
                RepoConfig {
                    name: "kuios-ai".to_string(),
                    url: "https://repo.kuios.org/ai".to_string(),
                    enabled: true,
                    priority: 20,
                    verify_signatures: true,
                    public_key: None,
                },
            ],
            paths: PathsConfig {
                cas_root: PathBuf::from("/var/lib/kui/pkg/cas"),
                pkg_root: PathBuf::from("/mnt/kui/pkg"),
                overlay_upper: PathBuf::from("/var/lib/kui/pkg/overlay-upper"),
                overlay_work: PathBuf::from("/var/lib/kui/pkg/overlay-work"),
                db_path: PathBuf::from("/var/lib/kui/pkg/db.sqlite"),
                model_cache: kui_dir.join("models"),
                log_dir: PathBuf::from("/var/log/kui"),
            },
            ai: AiConfig {
                enabled: true,
                default_backend: "llama.cpp".to_string(),
                npu_device: Some("/dev/intel-npu".to_string()),
                max_concurrent_models: 4,
                model_memory_limit_mb: 8192,
            },
            pkgfs: PkgfsConfig {
                mount_point: PathBuf::from("/mnt/kui/pkg"),
                merge_root: PathBuf::from("/usr"),
                enable_overlay: true,
            },
            network: NetworkConfig {
                timeout_seconds: 30,
                max_retries: 3,
                proxy: None,
                user_agent: format!("kui-pkg/{}", env!("CARGO_PKG_VERSION")),
            },
        }
    }
}

impl Config {
    pub fn load(config_path: Option<&str>, repo_overrides: &[String]) -> Result<Self> {
        let mut config = Self::default();

        // Load from file if provided
        if let Some(path) = config_path {
            let content = std::fs::read_to_string(path)
                .map_err(|e| Error::Config(format!("Failed to read config file: {}", e)))?;
            let file_config: Config = toml::from_str(&content)?;
            config = config.merge(file_config);
        } else {
            // Try default locations
            for path in Self::default_config_paths() {
                if path.exists() {
                    let content = std::fs::read_to_string(&path)
                        .map_err(|e| Error::Config(format!("Failed to read config file: {}", e)))?;
                    let file_config: Config = toml::from_str(&content)?;
                    config = config.merge(file_config);
                    break;
                }
            }
        }

        // Apply repo overrides from CLI
        for override_str in repo_overrides {
            if let Some((name, url)) = override_str.split_once('=') {
                config.repos.push(RepoConfig {
                    name: name.to_string(),
                    url: url.to_string(),
                    enabled: true,
                    priority: 5,
                    verify_signatures: true,
                    public_key: None,
                });
            }
        }

        // Sort repos by priority
        config.repos.sort_by_key(|r| -r.priority);

        // Ensure directories exist
        config.ensure_dirs()?;

        Ok(config)
    }

    fn default_config_paths() -> Vec<PathBuf> {
        vec![
            PathBuf::from("/etc/kui/pkg.toml"),
            PathBuf::from("/usr/etc/kui/pkg.toml"),
            dirs::config_dir().map(|p| p.join("kui/pkg.toml")).unwrap_or_default(),
        ]
    }

    fn merge(mut self, other: Config) -> Self {
        if !other.repos.is_empty() {
            self.repos = other.repos;
        }
        // Merge other fields (simplified)
        self.paths = other.paths;
        self.ai = other.ai;
        self.pkgfs = other.pkgfs;
        self.network = other.network;
        self
    }

    fn ensure_dirs(&self) -> Result<()> {
        let dirs = [
            &self.paths.cas_root,
            &self.paths.pkg_root,
            &self.paths.overlay_upper,
            &self.paths.overlay_work,
            &self.paths.model_cache,
            &self.paths.log_dir,
        ];

        for dir in dirs {
            if let Some(parent) = dir.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| Error::Config(format!("Failed to create dir {}: {}", dir.display(), e)))?;
            }
            std::fs::create_dir_all(dir)
                .map_err(|e| Error::Config(format!("Failed to create dir {}: {}", dir.display(), e)))?;
        }

        // Ensure db directory exists
        if let Some(parent) = self.paths.db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| Error::Config(format!("Failed to create db dir: {}", e)))?;
        }

        Ok(())
    }

    pub fn enabled_repos(&self) -> Vec<&RepoConfig> {
        self.repos.iter().filter(|r| r.enabled).collect()
    }
}