//! IPC Server (Unix Domain Socket)

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::{UnixListener, UnixStream};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{RwLock, mpsc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use crate::backend::{InferenceRequest, InferenceResponse, StreamToken, ModelConfig, ModelFormat, BackendType, DeviceType};
use crate::backend::{InferenceBackend, LoadedModel, BackendManager};
use crate::model::ModelRegistry;
use crate::scheduler::{InferenceScheduler, ScheduledRequest, Priority};
use crate::error::Result;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum IpcRequest {
    Generate {
        id: String,
        model: String,
        params: InferenceRequest,
    },
    GenerateStream {
        id: String,
        model: String,
        params: InferenceRequest,
    },
    LoadModel {
        id: String,
        config: ModelConfig,
    },
    UnloadModel {
        id: String,
        model: String,
    },
    ListModels,
    GetModelInfo { model: String },
    HealthCheck,
    Stats,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok { id: String, data: serde_json::Value },
    Error { id: String, message: String },
    StreamToken { id: String, token: String, is_final: bool, usage: Option<crate::backend::TokenUsage> },
    ModelList { models: Vec<ModelConfig> },
    ModelInfo { config: ModelConfig },
    Health { status: String },
    Stats { scheduler: crate::scheduler::SchedulerStats, backends: Vec<BackendStats> },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackendStats {
    pub name: String,
    pub loaded_models: usize,
    pub memory_mb: u64,
}

pub struct IpcServer {
    socket_path: PathBuf,
    model_registry: ModelRegistry,
    backend_manager: BackendManager,
    scheduler: InferenceScheduler,
    active_streams: Arc<RwLock<HashMap<String, mpsc::Sender<StreamToken>>>>,
}

impl IpcServer {
    pub fn new(
        socket_path: PathBuf,
        model_registry: ModelRegistry,
        backend_manager: BackendManager,
        scheduler: InferenceScheduler,
    ) -> Self {
        Self {
            socket_path,
            model_registry,
            backend_manager,
            scheduler,
            active_streams: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn run(&self) -> Result<()> {
        // Remove stale socket
        if self.socket_path.exists() {
            tokio::fs::remove_file(&self.socket_path).await.ok();
        }

        let listener = UnixListener::bind(&self.socket_path)?;
        tracing::info!("kuid listening on {}", self.socket_path.display());

        // Set permissions (world-readable/writable for user access)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = tokio::fs::metadata(&self.socket_path).await?.permissions();
            perms.set_mode(0o666);
            tokio::fs::set_permissions(&self.socket_path, perms).await.ok();
        }

        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let server = self.clone();
                    tokio::spawn(async move {
                        if let Err(e) = server.handle_connection(stream).await {
                            tracing::warn!("Connection error: {}", e);
                        }
                    });
                }
                Err(e) => {
                    tracing::error!("Accept error: {}", e);
                }
            }
        }
    }

    async fn handle_connection(&self, stream: UnixStream) -> Result<()> {
        let (rd, wr) = stream.into_split();
        let mut reader = BufReader::new(rd);
        let mut writer = wr;

        let mut line = String::new();
        loop {
            line.clear();
            let bytes = reader.read_line(&mut line).await?;
            if bytes == 0 {
                break;  // Connection closed
            }

            let line = line.trim();
            if line.is_empty() {
                continue;
            }

            match self.handle_request(line, &mut writer).await {
                Ok(()) => {}
                Err(e) => {
                    tracing::error!("Request handling error: {}", e);
                    let err_resp = IpcResponse::Error {
                        id: "unknown".to_string(),
                        message: e.to_string(),
                    };
                    let json = serde_json::to_string(&err_resp)?;
                    writer.write_all(json.as_bytes()).await?;
                    writer.write_all(b"\n").await?;
                    writer.flush().await?;
                }
            }
        }

        Ok(())
    }

    async fn handle_request(&self, line: &str, writer: &mut tokio::net::unix::OwnedWriteHalf) -> Result<()> {
        let request: IpcRequest = serde_json::from_str(line)?;

        match request {
            IpcRequest::Generate { id, model, params } => {
                self.handle_generate(id, model, params, writer).await?;
            }
            IpcRequest::GenerateStream { id, model, params } => {
                self.handle_generate_stream(id, model, params, writer).await?;
            }
            IpcRequest::LoadModel { id, config } => {
                self.handle_load_model(id, config).await?;
            }
            IpcRequest::UnloadModel { id, model } => {
                self.handle_unload_model(id, model).await?;
            }
            IpcRequest::ListModels => {
                self.handle_list_models(writer).await?;
            }
            IpcRequest::GetModelInfo { model } => {
                self.handle_get_model_info(model, writer).await?;
            }
            IpcRequest::HealthCheck => {
                self.handle_health_check(writer).await?;
            }
            IpcRequest::Stats => {
                self.handle_stats(writer).await?;
            }
        }

        Ok(())
    }

    async fn handle_generate(
        &self,
        id: String,
        model_name: String,
        params: InferenceRequest,
        writer: &mut tokio::net::unix::OwnedWriteHalf,
    ) -> Result<()> {
        // Get or load model
        let model = self.get_or_load_model(&model_name).await?;

        // Generate
        let response = model.generate(params).await?;

        let resp = IpcResponse::Ok {
            id,
            data: serde_json::to_value(response)?,
        };
        let json = serde_json::to_string(&resp)?;
        writer.write_all(json.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;

        Ok(())
    }

    async fn handle_generate_stream(
        &self,
        id: String,
        model_name: String,
        params: InferenceRequest,
        writer: &mut tokio::net::unix::OwnedWriteHalf,
    ) -> Result<()> {
        let model = self.get_or_load_model(&model_name).await?;

        let (tx, mut rx) = mpsc::channel::<StreamToken>(32);

        // Register stream
        {
            let mut streams = self.active_streams.write().await;
            streams.insert(id.clone(), tx);
        }

        // Start generation in background
        let model_clone = model.clone();
        let id_clone = id.clone();
        tokio::spawn(async move {
            if let Err(e) = model_clone.generate_stream(params, tx).await {
                tracing::error!("Stream generation error: {}", e);
            }
        });

        // Stream responses
        while let Some(token) = rx.recv().await {
            let resp = IpcResponse::StreamToken {
                id: id_clone.clone(),
                token: token.token,
                is_final: token.is_final,
                usage: token.usage,
            };
            let json = serde_json::to_string(&resp)?;
            writer.write_all(json.as_bytes()).await?;
            writer.write_all(b"\n").await?;
            writer.flush().await?;

            if token.is_final {
                break;
            }
        }

        // Cleanup
        {
            let mut streams = self.active_streams.write().await;
            streams.remove(&id);
        }

        Ok(())
    }

    async fn handle_load_model(&self, id: String, config: ModelConfig) -> Result<()> {
        let backend = self.backend_manager.select_backend(&config)?;
        self.model_registry.load_model(&config.name, backend).await?;

        let resp = IpcResponse::Ok {
            id,
            data: serde_json::json!({"status": "loaded"}),
        };
        // Would send to writer if we had it here
        Ok(())
    }

    async fn handle_unload_model(&self, id: String, model: String) -> Result<()> {
        self.model_registry.unload_model(&model).await?;

        let resp = IpcResponse::Ok {
            id,
            data: serde_json::json!({"status": "unloaded"}),
        };
        Ok(())
    }

    async fn handle_list_models(&self, writer: &mut tokio::net::unix::OwnedWriteHalf) -> Result<()> {
        let models = self.model_registry.list_models().await;
        let resp = IpcResponse::ModelList { models };
        let json = serde_json::to_string(&resp)?;
        writer.write_all(json.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
        Ok(())
    }

    async fn handle_get_model_info(&self, model: String, writer: &mut tokio::net::unix::OwnedWriteHalf) -> Result<()> {
        let config = self.model_registry.get_config(&model).await?;
        let resp = IpcResponse::ModelInfo { config };
        let json = serde_json::to_string(&resp)?;
        writer.write_all(json.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
        Ok(())
    }

    async fn handle_health_check(&self, writer: &mut tokio::net::unix::OwnedWriteHalf) -> Result<()> {
        let resp = IpcResponse::Health { status: "ok".to_string() };
        let json = serde_json::to_string(&resp)?;
        writer.write_all(json.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
        Ok(())
    }

    async fn handle_stats(&self, writer: &mut tokio::net::unix::OwnedWriteHalf) -> Result<()> {
        let scheduler_stats = self.scheduler.stats().await;
        let resp = IpcResponse::Stats {
            scheduler: scheduler_stats,
            backends: vec![],  // Would collect from backend manager
        };
        let json = serde_json::to_string(&resp)?;
        writer.write_all(json.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
        Ok(())
    }

    async fn get_or_load_model(&self, name: &str) -> Result<Arc<dyn LoadedModel>> {
        // Check if loaded
        if let Some(model) = self.model_registry.get_loaded(name).await {
            return Ok(model);
        }

        // Load model
        let config = self.model_registry.get_config(name).await?;
        let backend = self.backend_manager.select_backend(&config)?;
        self.model_registry.load_model(name, backend).await
    }
}

impl Clone for IpcServer {
    fn clone(&self) -> Self {
        Self {
            socket_path: self.socket_path.clone(),
            model_registry: self.model_registry.clone(),
            backend_manager: BackendManager::new("llama.cpp".to_string(), None).unwrap(),
            scheduler: self.scheduler.clone(),
            active_streams: self.active_streams.clone(),
        }
    }
}