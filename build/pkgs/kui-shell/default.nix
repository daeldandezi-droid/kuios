{ lib, stdenv, fetchurl, pkg-config, rustPlatform, openssl, sqlite, protobuf }:

rustPlatform.buildRustPackage rec {
  pname = "kui-shell";
  version = "1.0.0";

  src = ./.;

  cargoSha256 = lib.fakeSha256;

  nativeBuildInputs = [ pkg-config protobuf ];
  buildInputs = [ openssl sqlite ];

  # Build a simple AI shell that connects to kuid
  # This is a placeholder - the real kui-shell would be in the main kuios repo
  buildPhase = ''
    cat > Cargo.toml << 'EOF'
[package]
name = "kui-shell"
version = "1.0.0"
edition = "2021"

[dependencies]
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
anyhow = "1"
clap = { version = "4", features = ["derive"] }
tokio-stream = "0.1"
futures = "0.3"
tracing = "0.1"
tracing-subscriber = "0.3"
uuid = { version = "1", features = ["v4", "serde"] }
EOF

    mkdir -p src

    cat > src/main.rs << 'EOF'
use anyhow::Result;
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::net::UnixStream;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio_stream::StreamExt;
use tracing::{info, error};

const KUID_SOCKET: &str = "/run/kuid.sock";

#[derive(Parser)]
#[command(name = "kui-shell", version, about = "KuiOS AI Shell Assistant")]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    #[arg(long, default_value = KUID_SOCKET)]
    socket: PathBuf,

    #[arg(long, default_value = "info")]
    log_level: String,
}

#[derive(Subcommand)]
enum Commands {
    /// Start interactive chat session
    Chat {
        #[arg(short, long)]
        model: Option<String>,

        #[arg(short, long)]
        system: Option<String>,

        #[arg(long)]
        stream: bool,
    },

    /// Run single inference
    Run {
        prompt: String,

        #[arg(short, long)]
        model: Option<String>,

        #[arg(long)]
        max_tokens: Option<u32>,

        #[arg(long)]
        temperature: Option<f32>,

        #[arg(long)]
        stream: bool,
    },

    /// Run as daemon
    Daemon,

    /// Show daemon status
    Status,

    /// List available models
    Models,
}

#[derive(Serialize, Deserialize)]
struct JsonRpcRequest {
    jsonrpc: String,
    id: u64,
    method: String,
    params: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
struct JsonRpcResponse {
    jsonrpc: String,
    id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Serialize, Deserialize)]
struct JsonRpcError {
    code: i32,
    message: String,
}

#[derive(Serialize, Deserialize)]
struct InferenceRequest {
    model: Option<String>,
    prompt: String,
    max_tokens: Option<u32>,
    temperature: Option<f32>,
    stream: bool,
}

#[derive(Serialize, Deserialize)]
struct InferenceResponse {
    text: String,
    tokens: u32,
    done: bool,
}

#[derive(Serialize, Deserialize)]
struct ModelInfo {
    name: String,
    size: u64,
    format: String,
    backend: String,
    loaded: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Initialize logging
    tracing_subscriber::fmt()
        .with_max_level(cli.log_level.parse().unwrap_or(tracing::Level::INFO))
        .init();

    match cli.command {
        Commands::Chat { model, system, stream } => {
            run_chat(cli.socket, model, system, stream).await?;
        }
        Commands::Run { prompt, model, max_tokens, temperature, stream } => {
            run_inference(cli.socket, prompt, model, max_tokens, temperature, stream).await?;
        }
        Commands::Daemon => {
            run_daemon(cli.socket).await?;
        }
        Commands::Status => {
            show_status(cli.socket).await?;
        }
        Commands::Models => {
            list_models(cli.socket).await?;
        }
    }

    Ok(())
}

async fn connect_kuid(socket: PathBuf) -> Result<UnixStream> {
    UnixStream::connect(socket).await.map_err(|e| anyhow::anyhow!("Failed to connect to kuid: {}", e))
}

async fn send_request(stream: &mut UnixStream, method: &str, params: serde_json::Value) -> Result<JsonRpcResponse> {
    let request = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: rand::random(),
        method: method.to_string(),
        params,
    };

    let data = serde_json::to_vec(&request)?;
    stream.write_all(&data).await?;
    stream.write_all(b"\n").await?;
    stream.flush().await?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await?;

    let response: JsonRpcResponse = serde_json::from_str(&line)?;
    Ok(response)
}

async fn run_inference(socket: PathBuf, prompt: String, model: Option<String>, max_tokens: Option<u32>, temperature: Option<f32>, stream: bool) -> Result<()> {
    let mut stream = connect_kuid(socket).await?;

    let params = serde_json::to_value(InferenceRequest {
        model,
        prompt,
        max_tokens,
        temperature,
        stream,
    })?;

    let response = send_request(&mut stream, "infer", params).await?;

    if let Some(error) = response.error {
        error!("Inference error: {}", error.message);
        return Err(anyhow::anyhow!("Inference failed: {}", error.message));
    }

    if let Some(result) = response.result {
        if stream {
            // Handle streaming response
            let text = result["text"].as_str().unwrap_or("");
            print!("{}", text);
            std::io::Write::flush(&mut std::io::stdout())?;
        } else {
            let text = result["text"].as_str().unwrap_or("");
            println!("{}", text);
        }
    }

    Ok(())
}

async fn run_chat(socket: PathBuf, model: Option<String>, system: Option<String>, stream: bool) -> Result<()> {
    use std::io::{self, Write};

    println!("KuiOS AI Chat - Type 'exit' or 'quit' to leave");
    println!("Model: {}", model.as_deref().unwrap_or("default"));
    if let Some(sys) = system {
        println!("System: {}", sys);
    }
    println!();

    let mut conversation: Vec<serde_json::Value> = vec![];

    if let Some(sys) = system {
        conversation.push(serde_json::json!({
            "role": "system",
            "content": sys
        }));
    }

    loop {
        print!("you> ");
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let input = input.trim();

        if input.is_empty() {
            continue;
        }

        if input == "exit" || input == "quit" {
            break;
        }

        conversation.push(serde_json::json!({
            "role": "user",
            "content": input
        }));

        // Build prompt from conversation
        let prompt = conversation.iter()
            .map(|m| format!("{}: {}", m["role"], m["content"]))
            .collect::<Vec<_>>()
            .join("\n") + "\nassistant:";

        let mut stream = connect_kuid(socket.clone()).await?;

        let params = serde_json::to_value(InferenceRequest {
            model: model.clone(),
            prompt,
            max_tokens: Some(2048),
            temperature: Some(0.7),
            stream,
        })?;

        let response = send_request(&mut stream, "infer", params).await?;

        if let Some(error) = response.error {
            error!("Chat error: {}", error.message);
            println!("Error: {}", error.message);
            continue;
        }

        if let Some(result) = response.result {
            let text = result["text"].as_str().unwrap_or("").to_string();

            if stream {
                print!("assistant> ");
                io::stdout().flush()?;
                // In streaming mode, we'd handle partial responses
                println!("{}", text);
            } else {
                println!("assistant> {}", text);
            }

            conversation.push(serde_json::json!({
                "role": "assistant",
                "content": text
            }));
        }
    }

    Ok(())
}

async fn run_daemon(socket: PathBuf) -> Result<()> {
    info!("Starting KuiOS AI Shell daemon");
    // In daemon mode, we'd listen for local connections
    // and forward to kuid
    loop {
        tokio::time::sleep(tokio::time::Duration::from_secs(60)).await;
    }
}

async fn show_status(socket: PathBuf) -> Result<()> {
    let mut stream = connect_kuid(socket).await?;
    let response = send_request(&mut stream, "status", serde_json::json!({})).await?;

    if let Some(error) = response.error {
        println!("Error: {}", error.message);
    } else if let Some(result) = response.result {
        println!("KuiOS AI Daemon Status:");
        println!("  Status: {}", result["status"].as_str().unwrap_or("unknown"));
        if let Some(model) = result["model"].as_str() {
            println!("  Model: {}", model);
        }
        if let Some(backend) = result["backend"].as_str() {
            println!("  Backend: {}", backend);
        }
        if let Some(loaded) = result["models_loaded"].as_u64() {
            println!("  Models Loaded: {}", loaded);
        }
    }

    Ok(())
}

async fn list_models(socket: PathBuf) -> Result<()> {
    let mut stream = connect_kuid(socket).await?;
    let response = send_request(&mut stream, "list_models", serde_json::json!({})).await?;

    if let Some(error) = response.error {
        println!("Error: {}", error.message);
    } else if let Some(result) = response.result {
        if let Some(models) = result.as_array() {
            println!("Available Models:");
            for model in models {
                let name = model["name"].as_str().unwrap_or("unknown");
                let size = model["size"].as_u64().unwrap_or(0);
                let format = model["format"].as_str().unwrap_or("unknown");
                let backend = model["backend"].as_str().unwrap_or("unknown");
                let loaded = model["loaded"].as_bool().unwrap_or(false);

                let size_str = if size > 1024*1024*1024 {
                    format!("{:.1} GB", size as f64 / (1024.0*1024.0*1024.0))
                } else if size > 1024*1024 {
                    format!("{:.1} MB", size as f64 / (1024.0*1024.0))
                } else {
                    format!("{} B", size)
                };

                let status = if loaded { " [LOADED]" } else { "" };
                println!("  {} ({}, {}, {}){}", name, size_str, format, backend, status);
            }
        }
    }

    Ok(())
}
EOF

    cargo build --release
  '';

  installPhase = ''
    mkdir -p $out/bin
    cp target/release/kui-shell $out/bin/

    # Create desktop entry
    mkdir -p $out/share/applications
    cat > $out/share/applications/kui-shell.desktop << 'EOF'
[Desktop Entry]
Name=KuiOS AI Shell
Comment=AI-powered shell assistant
Exec=kui-shell chat
Icon=kuios
Terminal=true
Type=Application
Categories=System;Utility;Development;
Keywords=ai;llm;shell;assistant;
StartupNotify=true
EOF
  '';
}