//! Upgrade command implementation

use clap::Args;
use crate::error::{Error, Result};
use crate::util::config::Config;
use crate::db::PackageDb;
use crate::repo::RepoManager;

#[derive(Args, Debug)]
pub struct UpgradeArgs {
    /// Specific packages to upgrade
    #[arg(value_name = "PACKAGE")]
    pub packages: Vec<String>,

    /// Upgrade AI models only
    #[arg(long)]
    pub ai_only: bool,

    /// Dry run
    #[arg(long)]
    pub dry_run: bool,

    /// Force upgrade even if version same
    #[arg(long)]
    pub force: bool,
}

pub async fn cmd_upgrade(config: Config, args: UpgradeArgs) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;
    let repo = RepoManager::new(config.clone())?;

    // Sync repositories first
    repo.sync_all(&db)?;

    let installed = db.list_packages(false)?;
    let to_upgrade = if args.packages.is_empty() {
        // Upgrade all
        installed.iter().filter(|p| !args.ai_only || p.manifest.model.is_some()).collect()
    } else {
        // Upgrade specific
        installed.iter().filter(|p| args.packages.contains(&p.manifest.name)).collect()
    };

    if to_upgrade.is_empty() {
        println!("Nothing to upgrade");
        return Ok(());
    }

    println!("Checking for upgrades...");
    for pkg in to_upgrade {
        check_and_upgrade(&config, &db, &repo, pkg, &args).await?;
    }

    Ok(())
}

async fn check_and_upgrade(
    config: &Config,
    db: &PackageDb,
    repo: &RepoManager,
    installed: &crate::db::InstalledPackage,
    args: &UpgradeArgs,
) -> Result<()> {
    // Search for newer version in repos
    let remote = repo.search(&db, &installed.manifest.name)?;
    let latest = remote.iter()
        .filter(|p| p.name == installed.manifest.name && p.architecture == installed.manifest.architecture)
        .max_by_key(|p| &p.version);

    if let Some(latest) = latest {
        if latest.version != installed.manifest.version || args.force {
            println!("Upgrade available: {} {} -> {}", installed.manifest.name, installed.manifest.version, latest.version);

            if args.dry_run {
                println!("  (dry run)");
                return Ok(());
            }

            // Perform upgrade (remove old, install new)
            // TODO: Implement atomic upgrade via transaction
            println!("  Upgrading...");
            // This would call install command logic
        } else {
            println!("{} is up to date ({})", installed.manifest.name, installed.manifest.version);
        }
    } else {
        println!("{} not found in repositories", installed.manifest.name);
    }

    Ok(())
}