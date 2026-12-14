//! Install command implementation

use clap::Args;
use std::path::PathBuf;
use crate::error::{Error, Result};
use crate::util::config::Config;
use crate::package::manifest::{Manifest, Dependency};
use crate::db::PackageDb;
use crate::cas::CasManager;
use crate::repo::RepoManager;
use crate::util::kernel::kernel_install;

#[derive(Args, Debug)]
pub struct InstallArgs {
    /// Package name or path to .kpkg file
    #[arg(required = true)]
    pub packages: Vec<String>,

    /// Install specific version
    #[arg(short, long)]
    pub version: Option<String>,

    /// Install as dependency (not explicit)
    #[arg(long)]
    pub as_deps: bool,

    /// Don't activate in merge view
    #[arg(long)]
    pub no_merge: bool,

    /// Skip dependency resolution
    #[arg(long)]
    pub no_deps: bool,

    /// Force reinstall
    #[arg(long)]
    pub force: bool,

    /// Dry run only
    #[arg(long)]
    pub dry_run: bool,
}

pub async fn cmd_install(config: Config, args: InstallArgs) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;
    let cas = CasManager::new(&config)?;
    let repo = RepoManager::new(config.clone())?;

    for pkg_spec in &args.packages {
        install_package(&config, &db, &cas, &repo, pkg_spec, &args).await?;
    }

    Ok(())
}

async fn install_package(
    config: &Config,
    db: &PackageDb,
    cas: &CasManager,
    repo: &RepoManager,
    pkg_spec: &str,
    args: &InstallArgs,
) -> Result<()> {
    // Determine if it's a local file or package name
    let path = PathBuf::from(pkg_spec);
    let (manifest, kpkg_path) = if path.exists() && path.extension().map(|s| s == "kpkg").unwrap_or(false) {
        // Local .kpkg file
        let manifest = extract_manifest_from_kpkg(&path)?;
        (manifest, path.clone())
    } else {
        // Package name - resolve from repo
        let (name, version) = parse_package_spec(pkg_spec, args.version.as_deref())?;
        let repo_pkg = repo.get_package_info(&db, &name)?
            .ok_or_else(|| Error::PackageNotFound(format!("Package '{}' not found in repositories", name)))?;

        if let Some(v) = version {
            if v != repo_pkg.version {
                return Err(Error::VersionConflict(format!("Requested version {} but repo has {}", v, repo_pkg.version)));
            }
        }

        // Download package
        let dest = config.paths.cas_root.join("downloads").join(format!("{}-{}.kpkg", name, repo_pkg.version));
        std::fs::create_dir_all(dest.parent().unwrap())?;
        repo.download_package(&repo_pkg, &dest)?;

        let manifest = extract_manifest_from_kpkg(&dest)?;
        (manifest, dest)
    };

    // Check if already installed
    if db.is_installed(&manifest.name, Some(&manifest.version))? && !args.force {
        return Err(Error::PackageAlreadyInstalled(format!("{}@{} already installed", manifest.name, manifest.version)));
    }

    // Resolve dependencies
    if !args.no_deps {
        resolve_dependencies(&config, &db, &cas, repo, &manifest).await?;
    }

    if args.dry_run {
        println!("Would install: {}@{}", manifest.name, manifest.version);
        return Ok(());
    }

    // Install via kernel
    println!("Installing {}@{}...", manifest.name, manifest.version);
    let mount_id = kernel_install(&kpkg_path, &manifest, args.no_merge)?;

    // Record in database
    let installed = crate::db::InstalledPackage {
        manifest: manifest.clone(),
        mount_id,
        active: !args.no_merge,
        install_date: chrono::Utc::now().timestamp(),
        auto_installed: args.as_deps,
        explicit_install: !args.as_deps,
    };
    db.add_package(&installed)?;

    println!("Installed {}@{} (mount_id={})", manifest.name, manifest.version, mount_id);
    Ok(())
}

fn extract_manifest_from_kpkg(path: &PathBuf) -> Result<Manifest> {
    // TODO: Implement actual .kpkg parsing
    // For now, return a dummy manifest
    Err(Error::NotImplemented("kpkg parsing not yet implemented".to_string()))
}

fn parse_package_spec(spec: &str, version_override: Option<&str>) -> Result<(String, Option<String>)> {
    // Parse "name@version" or just "name"
    if let Some((name, version)) = spec.split_once('@') {
        Ok((name.to_string(), Some(version.to_string())))
    } else {
        Ok((spec.to_string(), version_override.map(|s| s.to_string())))
    }
}

async fn resolve_dependencies(
    config: &Config,
    db: &PackageDb,
    cas: &CasManager,
    repo: RepoManager,
    manifest: &Manifest,
) -> Result<()> {
    for dep in &manifest.depends {
        if db.is_installed(&dep.name, dep.version.as_deref())? {
            continue;  // Already satisfied
        }

        println!("Resolving dependency: {}", dep.name);
        // Recursive install would happen here
        // For now, just report
    }
    Ok(())
}