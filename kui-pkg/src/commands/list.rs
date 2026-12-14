//! List/Search/Info commands

use clap::Args;
use crate::error::{Error, Result};
use crate::util::config::Config;
use crate::db::PackageDb;
use crate::util::kernel::kernel_list;
use console::style;

#[derive(Args, Debug)]
pub struct ListArgs {
    /// Show only active packages
    #[arg(short, long)]
    pub active: bool,

    /// Show all packages including dependencies
    #[arg(short = 'a', long)]
    pub all: bool,

    /// Output format
    #[arg(long, value_enum, default_value = "table")]
    pub format: ListFormat,
}

#[derive(clap::ValueEnum, Clone, Debug)]
enum ListFormat {
    Table,
    Json,
    Minimal,
}

pub async fn cmd_list(config: Config, args: ListArgs) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;
    let packages = db.list_packages(args.active && !args.all)?;

    match args.format {
        ListFormat::Table => print_table(&packages),
        ListFormat::Json => print_json(&packages),
        ListFormat::Minimal => print_minimal(&packages),
    }

    // Also show kernel view
    if args.all {
        println!("\n--- Kernel pkgfs view ---");
        let kernel_pkgs = kernel_list(1000)?;
        for pkg in kernel_pkgs {
            let status = if pkg.active { style("active").green() } else { style("inactive").yellow() };
            println!("  {}@{} [{}] {}MB", pkg.name, pkg.version, status, pkg.installed_size / 1024 / 1024);
        }
    }

    Ok(())
}

fn print_table(packages: &[crate::db::InstalledPackage]) {
    use console::style;
    println!("{:<40} {:<15} {:<10} {:<12} {}",
        style("NAME").bold().cyan(),
        style("VERSION").bold(),
        style("STATUS").bold(),
        style("SIZE").bold(),
        style("TYPE").bold());

    for pkg in packages {
        let status = if pkg.active { style("active").green() } else { style("inactive").yellow() };
        let size_mb = pkg.manifest.installed_size / 1024 / 1024;
        let pkg_type = if pkg.manifest.model.is_some() { "model" } else { "pkg" };

        println!("{:<40} {:<15} {:<10} {:>10}MB {}",
            pkg.manifest.name, pkg.manifest.version, status, size_mb, pkg_type);
    }
    println!("\nTotal: {} packages", packages.len());
}

fn print_json(packages: &[crate::db::InstalledPackage]) {
    let output: Vec<_> = packages.iter().map(|p| serde_json::json!({
        "name": p.manifest.name,
        "version": p.manifest.version,
        "architecture": p.manifest.architecture,
        "active": p.active,
        "size_mb": p.manifest.installed_size / 1024 / 1024,
        "install_date": p.install_date,
        "auto_installed": p.auto_installed,
        "is_model": p.manifest.model.is_some(),
    })).collect();
    println!("{}", serde_json::to_string_pretty(&output).unwrap());
}

fn print_minimal(packages: &[crate::db::InstalledPackage]) {
    for pkg in packages {
        println!("{}@{}", pkg.manifest.name, pkg.manifest.version);
    }
}

#[derive(Args, Debug)]
pub struct SearchArgs {
    /// Search query
    #[arg(required = true)]
    pub query: String,

    /// Search in repositories too
    #[arg(short, long)]
    pub repos: bool,
}

pub async fn cmd_search(config: Config, args: SearchArgs) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;

    // Search local
    let local = db.search_packages(&args.query)?;
    if !local.is_empty() {
        println!("Installed packages:");
        for pkg in local {
            println!("  {}@{} ({})", pkg.manifest.name, pkg.manifest.version,
                if pkg.active { "active" } else { "inactive" });
        }
    }

    // Search repos
    if args.repos {
        let repo = crate::repo::RepoManager::new(config)?;
        let remote = repo.search(&db, &args.query)?;
        if !remote.is_empty() {
            println!("\nAvailable in repositories:");
            for pkg in remote {
                println!("  {}@{} [{}] - {}", pkg.name, pkg.version, pkg.repo_name, pkg.download_size / 1024 / 1024);
            }
        }
    }

    Ok(())
}

#[derive(Args, Debug)]
pub struct InfoArgs {
    /// Package name
    #[arg(required = true)]
    pub package: String,
}

pub async fn cmd_info(config: Config, args: InfoArgs) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;
    let pkg = db.get_package(&args.package)?
        .ok_or_else(|| Error::PackageNotFound(args.package.clone()))?;

    let m = &pkg.manifest;
    println!("Name:         {}", m.name);
    println!("Version:      {}", m.version);
    println!("Architecture: {}", m.architecture);
    println!("Summary:      {}", m.summary);
    println!("Description:  {}", m.description);
    println!("Maintainer:   {}", m.maintainer);
    println!("License:      {}", m.license);
    println!("Size:         {} MB (installed), {} MB (download)",
        m.installed_size / 1024 / 1024, m.download_size / 1024 / 1024);
    println!("Content Hash: {}", m.content_hash);
    println!("Status:       {}", if pkg.active { "Active" } else { "Inactive" });
    println!("Install Date: {}", chrono::DateTime::from_timestamp(pkg.install_date, 0).unwrap().format("%Y-%m-%d %H:%M:%S"));
    println!("Auto-installed: {}", if pkg.auto_installed { "yes" } else { "no" });

    if !m.depends.is_empty() {
        println!("\nDependencies:");
        for dep in &m.depends {
            println!("  {} {}", dep.name, dep.version.as_deref().unwrap_or(""));
        }
    }

    if !m.provides.is_empty() {
        println!("\nProvides: {}", m.provides.join(", "));
    }

    if !m.conflicts.is_empty() {
        println!("\nConflicts: {}", m.conflicts.join(", "));
    }

    if let Some(model) = &m.model {
        println!("\n--- Model Info ---");
        println!("Format:           {}", model.format);
        println!("Quantization:     {}", model.quantization);
        println!("Context Length:   {}", model.context_length);
        println!("Target Device:    {}", model.target_device);
        println!("Memory Required:  {} MB", model.memory_requirement_mb);
        if let Some(family) = &model.model_family {
            println!("Model Family:     {}", family);
        }
        if let Some(params) = &model.parameter_count {
            println!("Parameters:       {}", params);
        }
    }

    if let Some(ai) = &m.ai_runtime {
        println!("\n--- AI Runtime ---");
        println!("Backend:          {}", ai.backend);
        println!("Compute Profile:  {}", ai.compute_profile);
    }

    Ok(())
}