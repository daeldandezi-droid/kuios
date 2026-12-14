//! Remove command implementation

use clap::Args;
use crate::error::{Error, Result};
use crate::util::config::Config;
use crate::db::PackageDb;
use crate::util::kernel::kernel_remove;

#[derive(Args, Debug)]
pub struct RemoveArgs {
    /// Package name to remove
    #[arg(required = true)]
    pub packages: Vec<String>,

    /// Remove configuration files too
    #[arg(long)]
    pub purge_config: bool,

    /// Keep model files in CAS
    #[arg(long)]
    pub keep_models: bool,

    /// Force removal even if depended upon
    #[arg(long)]
    pub force: bool,

    /// Dry run only
    #[arg(long)]
    pub dry_run: bool,
}

pub async fn cmd_remove(config: Config, args: RemoveArgs) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;

    for pkg_name in &args.packages {
        remove_package(&db, pkg_name, &args)?;
    }

    Ok(())
}

fn remove_package(db: &PackageDb, name: &str, args: &RemoveArgs) -> Result<()> {
    // Find installed package
    let installed = db.get_package(name)?
        .ok_or_else(|| Error::PackageNotFound(format!("Package '{}' not installed", name)))?;

    if args.dry_run {
        println!("Would remove: {}@{}", installed.manifest.name, installed.manifest.version);
        return Ok(());
    }

    // Check for reverse dependencies (simplified)
    if !args.force {
        check_reverse_deps(db, &installed.manifest.name)?;
    }

    println!("Removing {}@{}...", installed.manifest.name, installed.manifest.version);

    // Remove via kernel
    kernel_remove(installed.mount_id, args.force, args.keep_models)?;

    // Remove from database
    db.remove_package(installed.manifest.id.unwrap_or(0))?;

    println!("Removed {}", installed.manifest.name);
    Ok(())
}

fn check_reverse_deps(db: &PackageDb, name: &str) -> Result<()> {
    // Query packages that depend on this one
    let mut stmt = db.conn.prepare(
        "SELECT p.name FROM packages p
         JOIN dependencies d ON p.id = d.package_id
         WHERE d.dep_name = ?"
    ).map_err(|e| Error::Database(e.to_string()))?;

    stmt.bind((1, name)).map_err(|e| Error::Database(e.to_string()))?;

    let mut dependents = Vec::new();
    while let Ok(sqlite::State::Row) = stmt.next() {
        dependents.push(stmt.read::<String, _>(0));
    }

    if !dependents.is_empty() {
        return Err(Error::DependencyResolution(format!(
            "Package '{}' is required by: {}", name, dependents.join(", ")
        )));
    }

    Ok(())
}