//! AI Model management commands

use clap::{Args, Subcommand};
use crate::error::{Error, Result};
use crate::util::config::Config;
use crate::db::PackageDb;

#[derive(Args, Debug)]
pub struct ModelArgs {
    #[command(subcommand)]
    pub command: ModelCommand,
}

#[derive(Subcommand, Debug)]
pub enum ModelCommand {
    /// List installed models
    List,
    /// Pull/download a model
    Pull {
        name: String,
        #[arg(short, long)]
        quantization: Option<String>,  // Q4_K_M, Q8_0, fp16, etc.
    },
    /// Run inference with a model
    Run {
        name: String,
        prompt: String,
        #[arg(short, long)]
        temperature: Option<f32>,
        #[arg(short, long)]
        max_tokens: Option<u32>,
        #[arg(short, long)]
        stream: bool,
    },
    /// Benchmark model performance
    Benchmark {
        name: String,
        #[arg(long)]
        device: Option<String>,  // npu, gpu, cpu
    },
    /// Remove a model
    Remove { name: String },
    /// Show model info
    Info { name: String },
    /// Search for models
    Search { query: String },
}

pub async fn cmd_model(config: Config, args: ModelArgs) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;

    match args.command {
        ModelCommand::List => {
            let packages = db.list_packages(false)?;
            let models: Vec<_> = packages.iter()
                .filter(|p| p.manifest.model.is_some())
                .collect();

            if models.is_empty() {
                println!("No models installed");
                return Ok(());
            }

            println!("Installed models:");
            for pkg in models {
                let m = pkg.manifest.model.as_ref().unwrap();
                let status = if pkg.active { "active" } else { "inactive" };
                println!("  {}@{} [{}] {} {} {}MB",
                    pkg.manifest.name, pkg.manifest.version, status,
                    m.format, m.quantization, m.memory_requirement_mb);
            }
        }
        ModelCommand::Pull { name, quantization } => {
            println!("Pulling model: {}", name);
            if let Some(q) = quantization {
                println!("  Quantization: {}", q);
            }
            // Would search repo for model package and install
            println!("(Model pulling not yet implemented)");
        }
        ModelCommand::Run { name, prompt, temperature, max_tokens, stream } => {
            run_inference(&config, &name, &prompt, temperature, max_tokens, stream).await?;
        }
        ModelCommand::Benchmark { name, device } => {
            println!("Benchmarking model: {}", name);
            if let Some(d) = device {
                println!("  Device: {}", d);
            }
            println!("(Benchmarking not yet implemented)");
        }
        ModelCommand::Remove { name } => {
            println!("Removing model: {}", name);
            // Would call remove command
        }
        ModelCommand::Info { name } => {
            let pkg = db.get_package(&name)?
                .ok_or_else(|| Error::PackageNotFound(name))?;
            if pkg.manifest.model.is_none() {
                return Err(Error::AiModel(format!("'{}' is not a model package", name)));
            }
            // Print detailed model info
            let m = pkg.manifest.model.unwrap();
            println!("Model: {}", pkg.manifest.name);
            println!("Version: {}", pkg.manifest.version);
            println!("Format: {}", m.format);
            println!("Quantization: {}", m.quantization);
            println!("Context Length: {}", m.context_length);
            println!("Target Device: {}", m.target_device);
            println!("Memory Required: {} MB", m.memory_requirement_mb);
        }
        ModelCommand::Search { query } => {
            println!("Searching models for: {}", query);
            // Would search model repo
        }
    }

    Ok(())
}

async fn run_inference(
    config: &Config,
    name: &str,
    prompt: &str,
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    stream: bool,
) -> Result<()> {
    // Connect to kuid daemon via Unix socket
    let sock_path = "/run/kuid.sock";
    if !std::path::Path::new(sock_path).exists() {
        return Err(Error::AiModel("kuid daemon not running".to_string()));
    }

    // TODO: Implement Unix socket communication with kuid
    // For now, just print what would happen
    println!("Running inference on {} with prompt: {}", name, prompt);
    println!("  Temperature: {:?}", temperature);
    println!("  Max tokens: {:?}", max_tokens);
    println!("  Stream: {}", stream);
    println!("\n(Actual inference requires kuid daemon connection - not yet implemented)");

    Ok(())
}