//! Model Registry

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;
use crate::backend::{ModelConfig, ModelFormat, BackendType, DeviceType};
use crate::backend::{InferenceBackend, LoadedModel};
use crate::error::Result;

pub struct ModelRegistry {
    models_dir: PathBuf,
    registry: Arc<RwLock<HashMap<String, ModelEntry>>>,
    loaded_models: Arc<RwLock<HashMap<String, Arc<dyn LoadedModel>>>>,
}

struct ModelEntry {
    config: ModelConfig,
    installed: bool,
    last_used: Option<std::time::SystemTime>,
}

impl ModelRegistry {
    pub fn new(models_dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&models_dir)?;
        Ok(Self {
            models_dir,
            registry: Arc::new(RwLock::new(HashMap::new())),
            loaded_models: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    pub async fn register(&self, config: ModelConfig) -> Result<()> {
        let mut reg = self.registry.write().await;
        reg.insert(config.name.clone(), ModelEntry {
            config,
            installed: true,
            last_used: None,
        });
        Ok(())
    }

    pub async fn unregister(&self, name: &str) -> Result<()> {
        let mut reg = self.registry.write().await;
        reg.remove(name);
        Ok(())
    }

    pub async fn get_config(&self, name: &str) -> Result<ModelConfig> {
        let reg = self.registry.read().await;
        reg.get(name)
            .map(|e| e.config.clone())
            .ok_or_else(|| crate::error::Error::ModelNotFound(name.to_string()))
    }

    pub async fn list_models(&self) -> Vec<ModelConfig> {
        let reg = self.registry.read().await;
        reg.values().map(|e| e.config.clone()).collect()
    }

    pub async fn load_model(&self, name: &str, backend: &dyn InferenceBackend) -> Result<Arc<dyn LoadedModel>> {
        // Check if already loaded
        {
            let loaded = self.loaded_models.read().await;
            if let Some(model) = loaded.get(name) {
                return Ok(model.clone());
            }
        }

        // Load new
        let config = self.get_config(name).await?;
        let model = backend.load_model(&config).await?;
        let arc_model = Arc::from(model);

        {
            let mut loaded = self.loaded_models.write().await;
            loaded.insert(name.to_string(), arc_model.clone());
        }

        // Update last used
        {
            let mut reg = self.registry.write().await;
            if let Some(entry) = reg.get_mut(name) {
                entry.last_used = Some(std::time::SystemTime::now());
            }
        }

        Ok(arc_model)
    }

    pub async fn unload_model(&self, name: &str) -> Result<()> {
        let mut loaded = self.loaded_models.write().await;
        loaded.remove(name);
        Ok(())
    }

    pub async fn is_loaded(&self, name: &str) -> bool {
        let loaded = self.loaded_models.read().await;
        loaded.contains_key(name)
    }

    pub async fn get_loaded(&self, name: &str) -> Option<Arc<dyn LoadedModel>> {
        let loaded = self.loaded_models.read().await;
        loaded.get(name).cloned()
    }

    pub async fn evict_lru(&self, keep: usize) -> Result<Vec<String>> {
        let mut reg = self.registry.write().await;
        let mut loaded = self.loaded_models.write().await;

        // Sort by last_used
        let mut entries: Vec<_> = reg.iter().filter(|(_, e)| e.last_used.is_some()).collect();
        entries.sort_by_key(|(_, e)| e.last_used.unwrap());

        let mut evicted = Vec::new();
        while loaded.len() > keep {
            if let Some((name, _)) = entries.pop() {
                loaded.remove(*name);
                evicted.push((*name).clone());
            } else {
                break;
            }
        }

        Ok(evicted)
    }

    /// Scan models directory for installed models
    pub async fn scan(&self) -> Result<()> {
        let mut entries = tokio::fs::read_dir(&self.models_dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            if path.is_dir() {
                // Look for model config
                let config_path = path.join("config.json");
                if config_path.exists() {
                    let content = tokio::fs::read_to_string(&config_path).await?;
                    let config: ModelConfig = serde_json::from_str(&content)?;
                    self.register(config).await?;
                }
            }
        }
        Ok(())
    }
}