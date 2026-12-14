//! Repository management commands

use clap::{Args, Subcommand};
use crate::error::{Error, Result};
use crate::util::config::Config;
use crate::db::PackageDb;
use crate::repo::RepoManager;

#[derive(Args, Debug)]
pub struct RepoArgs {
    #[command(subcommand)]
    pub command: RepoCommand,
}

#[derive(Subcommand, Debug)]
pub enum RepoCommand {
    /// List configured repositories
    List,
    /// Add a repository
    Add { name: String, url: String },
    /// Remove a repository
    Remove { name: String },
    /// Enable a repository
    Enable { name: String },
    /// Disable a repository
    Disable { name: String },
    /// Sync all repositories
    Sync,
    /// Show repository info
    Info { name: String },
}

pub async fn cmd_repo(config: Config, args: RepoArgs) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;
    let repo = RepoManager::new(config.clone())?;

    match args.command {
        RepoCommand::List => {
            for r in &config.repos {
                let status = if r.enabled { "enabled" } else { "disabled" };
                println!("{} [{}] - {} (priority: {})", r.name, status, r.url, r.priority);
            }
        }
        RepoCommand::Add { name, url } => {
            println!("Adding repository: {} = {}", name, url);
            // Would modify config file
            println!("(Config file modification not yet implemented)");
        }
        RepoCommand::Remove { name } => {
            println!("Removing repository: {}", name);
        }
        RepoCommand::Enable { name } => {
            println!("Enabling repository: {}", name);
        }
        RepoCommand::Disable { name } => {
            println!("Disabling repository: {}", name);
        }
        RepoCommand::Sync => {
            repo.sync_all(&db)?;
        }
        RepoCommand::Info { name } => {
            if let Some(r) = config.repos.iter().find(|r| r.name == name) {
                println!("Name: {}", r.name);
                println!("URL: {}", r.url);
                println!("Enabled: {}", r.enabled);
                println!("Priority: {}", r.priority);
                println!("Verify signatures: {}", r.verify_signatures);
            } else {
                return Err(Error::Repository(format!("Repository '{}' not found", name)));
            }
        }
    }

    Ok(())
}