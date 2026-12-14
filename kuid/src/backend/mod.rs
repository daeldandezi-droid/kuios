//! AI Backend abstraction

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::sync::mpsc;
use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    pub name: String,
    pub path: PathBuf,
    pub format: ModelFormat,
    pub quantization: String,
    pub context_length: u32,
    pub target_device: DeviceType,
    pub backend: BackendType,
    pub runtime_options: std::collections::HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ModelFormat {
    Gguf,
    Onnx,
    Safetensors,
    TensorRT,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum DeviceType {
    CPU,
    GPU,
    NPU,
    Auto,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum BackendType {
    LlamaCpp,
    OnnxRuntime,
    TensorRT,
    Auto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferenceRequest {
    pub prompt: String,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub top_k: Option<u32>,
    pub max_tokens: Option<u32>,
    pub stop_sequences: Vec<String>,
    pub stream: bool,
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferenceResponse {
    pub id: String,
    pub tokens: Vec<String>,
    pub usage: TokenUsage,
    pub finish_reason: FinishReason,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum FinishReason {
    Stop,
    Length,
    Error(String),
}

/// Streaming token
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamToken {
    pub id: String,
    pub token: String,
    pub is_final: bool,
    pub usage: Option<TokenUsage>,
}

/// Backend trait for different inference engines
#[async_trait]
pub trait InferenceBackend: Send + Sync {
    fn name(&self) -> &str;
    fn supported_formats(&self) -> Vec<ModelFormat>;
    fn supported_devices(&self) -> Vec<DeviceType>;

    async fn load_model(&self, config: &ModelConfig) -> Result<Box<dyn LoadedModel>>;
    async fn unload_model(&self, model: Box<dyn LoadedModel>) -> Result<()>;

    fn estimate_memory(&self, config: &ModelConfig) -> Result<u64>;
}

/// Loaded model instance
#[async_trait]
pub trait LoadedModel: Send + Sync {
    fn config(&self) -> &ModelConfig;
    fn name(&self) -> &str;

    async fn generate(&self, request: InferenceRequest) -> Result<InferenceResponse>;
    async fn generate_stream(&self, request: InferenceRequest, tx: mpsc::Sender<StreamToken>) -> Result<()>;

    async fn health_check(&self) -> Result<()>;
    fn stats(&self) -> ModelStats;
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelStats {
    pub total_requests: u64,
    pub total_tokens: u64,
    pub avg_latency_ms: f64,
    pub memory_usage_mb: u64,
    pub device_utilization: f32,
}

/// Backend manager
pub struct BackendManager {
    backends: Vec<Box<dyn InferenceBackend>>,
    default_backend: BackendType,
    npu_device: Option<PathBuf>,
}

impl BackendManager {
    pub fn new(default_backend: String, npu_device: Option<PathBuf>) -> Result<Self> {
        let mut backends: Vec<Box<dyn InferenceBackend>> = Vec::new();

        // Register llama.cpp backend
        #[cfg(feature = "llama-cpp")]
        {
            backends.push(Box::new(LlamaCppBackend::new(npu_device.clone())?));
        }

        // Register ONNX Runtime backend
        #[cfg(feature = "onnxruntime")]
        {
            backends.push(Box::new(OnnxRuntimeBackend::new()?));
        }

        if backends.is_empty() {
            return Err(crate::error::Error::BackendNotAvailable("No backends compiled in".to_string()));
        }

        let default = match default_backend.as_str() {
            "llama.cpp" => BackendType::LlamaCpp,
            "onnxruntime" => BackendType::OnnxRuntime,
            "tensorrt" => BackendType::TensorRT,
            _ => BackendType::Auto,
        };

        Ok(Self { backends, default_backend: default, npu_device })
    }

    pub fn get_backend(&self, backend_type: BackendType) -> Option<&dyn InferenceBackend> {
        self.backends.iter().find(|b| {
            match backend_type {
                BackendType::Auto => true,
                _ => std::mem::discriminant(&b.name()) == std::mem::discriminant(&backend_type)
            }
        }).map(|b| b.as_ref())
    }

    pub fn select_backend(&self, config: &ModelConfig) -> Result<&dyn InferenceBackend> {
        if config.backend != BackendType::Auto {
            return self.get_backend(config.backend.clone())
                .ok_or_else(|| crate::error::Error::BackendNotAvailable(format!("Backend {:?} not available", config.backend)));
        }

        // Auto-select based on format and device
        for backend in &self.backends {
            if backend.supported_formats().contains(&config.format) &&
               backend.supported_devices().contains(&config.target_device) {
                return Ok(backend.as_ref());
            }
        }

        // Fallback to first compatible
        for backend in &self.backends {
            if backend.supported_formats().contains(&config.format) {
                return Ok(backend.as_ref());
            }
        }

        Err(crate::error::Error::BackendNotAvailable("No compatible backend found".to_string()))
    }
}

// ────────────────────────────────────────────────────────────
// llama.cpp Backend
// ────────────────────────────────────────────────────────────

#[cfg(feature = "llama-cpp")]
mod llama_cpp {
    use super::*;
    use llama_cpp_2::{LlamaModel, LlamaContext, LlamaContextParams, LlamaModelParams};
    use std::sync::Arc;

    pub struct LlamaCppBackend {
        npu_device: Option<PathBuf>,
    }

    impl LlamaCppBackend {
        pub fn new(npu_device: Option<PathBuf>) -> Result<Self> {
            Ok(Self { npu_device })
        }
    }

    #[async_trait]
    impl InferenceBackend for LlamaCppBackend {
        fn name(&self) -> &str { "llama.cpp" }
        fn supported_formats(&self) -> Vec<ModelFormat> { vec![ModelFormat::Gguf] }
        fn supported_devices(&self) -> Vec<DeviceType> { vec![DeviceType::CPU, DeviceType::GPU, DeviceType::NPU] }

        async fn load_model(&self, config: &ModelConfig) -> Result<Box<dyn LoadedModel>> {
            // Build model params
            let mut model_params = LlamaModelParams::default()
                .with_n_gpu_layers(if config.target_device == DeviceType::NPU || config.target_device == DeviceType::GPU { 999 } else { 0 });

            if let Some(npu) = &self.npu_device {
                // NPU-specific params would go here
                model_params = model_params.with_npu_device(npu.to_string_lossy().to_string());
            }

            let model = LlamaModel::load_from_file(&config.path, &model_params)
                .map_err(|e| crate::error::Error::Model(format!("Failed to load model: {}", e)))?;

            let ctx_params = LlamaContextParams::default()
                .with_n_ctx(config.context_length as i32)
                .with_n_threads(num_cpus::get() as i32);

            let ctx = model.create_context(&ctx_params)
                .map_err(|e| crate::error::Error::Model(format!("Failed to create context: {}", e)))?;

            Ok(Box::new(LlamaCppModel {
                config: config.clone(),
                model: Arc::new(model),
                ctx: Arc::new(tokio::sync::Mutex::new(ctx)),
            }))
        }

        async fn unload_model(&self, model: Box<dyn LoadedModel>) -> Result<()> {
            // Model dropped here
            Ok(())
        }

        fn estimate_memory(&self, config: &ModelConfig) -> Result<u64> {
            // Rough estimate: model size + context
            Ok(1024 * 1024 * 1024) // 1GB default
        }
    }

    pub struct LlamaCppModel {
        config: ModelConfig,
        model: Arc<LlamaModel>,
        ctx: Arc<tokio::sync::Mutex<LlamaContext>>,
    }

    #[async_trait]
    impl LoadedModel for LlamaCppModel {
        fn config(&self) -> &ModelConfig { &self.config }
        fn name(&self) -> &str { &self.config.name }

        async fn generate(&self, request: InferenceRequest) -> Result<InferenceResponse> {
            let mut ctx = self.ctx.lock().await;
            // Implementation would use llama.cpp APIs
            // This is a placeholder
            Ok(InferenceResponse {
                id: uuid::Uuid::new_v4().to_string(),
                tokens: vec!["[llama.cpp inference not fully implemented]".to_string()],
                usage: TokenUsage { prompt_tokens: 0, completion_tokens: 0, total_tokens: 0 },
                finish_reason: FinishReason::Stop,
            })
        }

        async fn generate_stream(&self, request: InferenceRequest, tx: mpsc::Sender<StreamToken>) -> Result<()> {
            // Streaming implementation
            let _ = tx.send(StreamToken {
                id: uuid::Uuid::new_v4().to_string(),
                token: "[streaming not implemented]".to_string(),
                is_final: true,
                usage: None,
            }).await;
            Ok(())
        }

        async fn health_check(&self) -> Result<()> {
            Ok(())
        }

        fn stats(&self) -> ModelStats {
            ModelStats::default()
        }
    }
}

#[cfg(feature = "llama-cpp")]
use llama_cpp::{LlamaCppBackend, LlamaCppModel};

// ────────────────────────────────────────────────────────────
// ONNX Runtime Backend
// ────────────────────────────────────────────────────────────

#[cfg(feature = "onnxruntime")]
mod onnx_runtime {
    use super::*;
    use ort::{Session, SessionBuilder, GraphOptimizationLevel};
    use std::sync::Arc;

    pub struct OnnxRuntimeBackend;

    impl OnnxRuntimeBackend {
        pub fn new() -> Result<Self> {
            Ok(Self)
        }
    }

    #[async_trait]
    impl InferenceBackend for OnnxRuntimeBackend {
        fn name(&self) -> &str { "onnxruntime" }
        fn supported_formats(&self) -> Vec<ModelFormat> { vec![ModelFormat::Onnx] }
        fn supported_devices(&self) -> Vec<DeviceType> { vec![DeviceType::CPU, DeviceType::GPU, DeviceType::NPU] }

        async fn load_model(&self, config: &ModelConfig) -> Result<Box<dyn LoadedModel>> {
            let mut builder = SessionBuilder::new()
                .map_err(|e| crate::error::Error::Backend(e.to_string()))?;

            builder = builder.with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(|e| crate::error::Error::Backend(e.to_string()))?;

            // Configure execution provider based on device
            match config.target_device {
                DeviceType::GPU => {
                    #[cfg(feature = "cuda")]
                    builder = builder.with_cuda(ort::CUDAExecutionProviderOptions::default())
                        .map_err(|e| crate::error::Error::Backend(e.to_string()))?;
                }
                DeviceType::NPU => {
                    // Intel NPU / DirectML
                    #[cfg(feature = "directml")]
                    builder = builder.with_directml(ort::DirectMLExecutionProviderOptions::default())
                        .map_err(|e| crate::error::Error::Backend(e.to_string()))?;
                }
                _ => {}
            }

            let session = builder.commit_from_file(&config.path)
                .map_err(|e| crate::error::Error::Model(format!("Failed to load ONNX model: {}", e)))?;

            Ok(Box::new(OnnxModel {
                config: config.clone(),
                session: Arc::new(session),
            }))
        }

        async fn unload_model(&self, model: Box<dyn LoadedModel>) -> Result<()> {
            Ok(())
        }

        fn estimate_memory(&self, config: &ModelConfig) -> Result<u64> {
            Ok(512 * 1024 * 1024) // 512MB default
        }
    }

    pub struct OnnxModel {
        config: ModelConfig,
        session: Arc<Session>,
    }

    #[async_trait]
    impl LoadedModel for OnnxModel {
        fn config(&self) -> &ModelConfig { &self.config }
        fn name(&self) -> &str { &self.config.name }

        async fn generate(&self, request: InferenceRequest) -> Result<InferenceResponse> {
            // ONNX inference implementation
            Ok(InferenceResponse {
                id: uuid::Uuid::new_v4().to_string(),
                tokens: vec!["[ONNX inference not fully implemented]".to_string()],
                usage: TokenUsage { prompt_tokens: 0, completion_tokens: 0, total_tokens: 0 },
                finish_reason: FinishReason::Stop,
            })
        }

        async fn generate_stream(&self, request: InferenceRequest, tx: mpsc::Sender<StreamToken>) -> Result<()> {
            let _ = tx.send(StreamToken {
                id: uuid::Uuid::new_v4().to_string(),
                token: "[streaming not implemented]".to_string(),
                is_final: true,
                usage: None,
            }).await;
            Ok(())
        }

        async fn health_check(&self) -> Result<()> {
            Ok(())
        }

        fn stats(&self) -> ModelStats {
            ModelStats::default()
        }
    }
}

#[cfg(feature = "onnxruntime")]
use onnx_runtime::{OnnxRuntimeBackend, OnnxModel};