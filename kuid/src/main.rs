//! KuiOS AI Inference Daemon (kuid)

use clap::Parser;
use std::path::PathBuf;
use tracing_subscriber::{EnvFilter, fmt::format::FmtSpan};

mod backend;
mod model;
mod ipc;
mod scheduler;
mod error;

use backend::*;
use ipc::*;
use scheduler::*;
use error::Result;

#[derive(Parser, Debug)]
#[command(name = "kuid", version, about = "KuiOS AI Inference Daemon")]
struct Args {
    /// Socket path for IPC
    #[arg(short, long, default_value = "/run/kuid.sock")]
    socket: PathBuf,

    /// Model directory
    #[arg(short, long, default_value = "/var/lib/kui/models")]
    model_dir: PathBuf,

    /// Maximum concurrent models
    #[arg(long, default_value = "4")]
    max_models: usize,

    /// Default backend
    #[arg(long, default_value = "llama.cpp")]
    default_backend: String,

    /// NPU device path
    #[arg(long)]
    npu_device: Option<PathBuf>,

    /// Enable verbose logging
    #[arg(short, long)]
    verbose: bool,

    /// Run in foreground (don't daemonize)
    #[arg(long)]
    foreground: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Initialize tracing
    let filter = if args.verbose {
        EnvFilter::new("debug")
    } else {
        EnvFilter::new("info")
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_span_events(FmtSpan::CLOSE)
        .init();

    tracing::info!("Starting kuid v{}", env!("CARGO_PKG_VERSION"));

    // Create runtime components
    let model_registry = ModelRegistry::new(args.model_dir.clone())?;
    let backend_manager = BackendManager::new(
        args.default_backend.clone(),
        args.npu_device.clone(),
    )?;
    let scheduler = InferenceScheduler::new(args.max_models);

    // Start IPC server
    let ipc_server = IpcServer::new(
        args.socket.clone(),
        model_registry,
        backend_manager,
        scheduler,
    );

    // Handle signals
    let shutdown = setup_signal_handler();

    // Run server
    tokio::select! {
        result = ipc_server.run() => {
            if let Err(e) = result {
                tracing::error!("IPC server error: {}", e);
            }
        }
        _ = shutdown => {
            tracing::info!("Shutdown signal received");
        }
    }

    tracing::info!("kuid stopped");
    Ok(())
}

fn setup_signal_handler() -> tokio::signal::unix::Signal {
    use tokio::signal::unix::{signal, SignalKind};
    let mut sigterm = signal(SignalKind::terminate()).expect("Failed to register SIGTERM");
    let mut sigint = signal(SignalKind::interrupt()).expect("Failed to register SIGINT");

    async move {
        tokio::select! {
            _ = sigterm.recv() => {}
            _ = sigint.recv() => {}
        }
    }
}