//! KuiOS Package Manager - Main Entry Point

use clap::{Parser, Subcommand};
use tracing_subscriber::{EnvFilter, fmt::format::FmtSpan};

mod commands;
mod repo;
mod package;
mod cas;
mod db;
mod ai;
mod util;
mod error;

use commands::*;
use error::Result;

#[derive(Parser)]
#[command(name = "kui-pkg", version, about = "KuiOS Package Manager", long_about = None)]
struct Cli {
    /// Configuration file path
    #[arg(short, long, global = true)]
    config: Option<String>,

    /// Repository configuration override
    #[arg(long, global = true)]
    repo: Vec<String>,

    /// Enable verbose output
    #[arg(short, long, global = true)]
    verbose: bool,

    /// Output format
    #[arg(long, global = true, value_enum, default_value = "text")]
    output: OutputFormat,

    #[command(subcommand)]
    command: Commands,
}

#[derive(clap::ValueEnum, Clone, Debug)]
enum OutputFormat {
    Text,
    Json,
    Yaml,
}

#[derive(Subcommand)]
enum Commands {
    /// Install a package
    Install(InstallArgs),

    /// Remove a package
    Remove(RemoveArgs),

    /// Upgrade packages
    Upgrade(UpgradeArgs),

    /// Search for packages
    Search(SearchArgs),

    /// List installed packages
    List(ListArgs),

    /// Show package information
    Info(InfoArgs),

    /// Verify package integrity
    Verify(VerifyArgs),

    /// Garbage collect unused CAS blobs
    Gc(GcArgs),

    /// System health check
    Doctor(DoctorArgs),

    /// Manage package repositories
    Repo(RepoArgs),

    /// Manage AI models
    Model(ModelArgs),

    /// Transaction management
    Transaction(TransactionArgs),

    /// Generate shell completions
    Completion(CompletionArgs),
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Initialize tracing
    let filter = if cli.verbose {
        EnvFilter::new("debug")
    } else {
        EnvFilter::new("info")
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_span_events(FmtSpan::CLOSE)
        .init();

    // Load configuration
    let config = Config::load(cli.config.as_deref(), &cli.repo)?;

    // Execute command
    let result = match cli.command {
        Commands::Install(args) => cmd_install(config, args).await,
        Commands::Remove(args) => cmd_remove(config, args).await,
        Commands::Upgrade(args) => cmd_upgrade(config, args).await,
        Commands::Search(args) => cmd_search(config, args).await,
        Commands::List(args) => cmd_list(config, args).await,
        Commands::Info(args) => cmd_info(config, args).await,
        Commands::Verify(args) => cmd_verify(config, args).await,
        Commands::Gc(args) => cmd_gc(config, args).await,
        Commands::Doctor(args) => cmd_doctor(config, args).await,
        Commands::Repo(args) => cmd_repo(config, args).await,
        Commands::Model(args) => cmd_model(config, args).await,
        Commands::Transaction(args) => cmd_transaction(config, args).await,
        Commands::Completion(args) => cmd_completion(args),
    };

    // Handle output formatting
    if let Err(e) = &result {
        match cli.output {
            OutputFormat::Json => {
                eprintln!("{}", serde_json::json!({"error": e.to_string()}));
            }
            _ => {
                eprintln!("Error: {}", e);
            }
        }
        std::process::exit(1);
    }

    Ok(())
}