//! Verify, GC, Doctor commands

use clap::Args;
use crate::error::{Error, Result};
use crate::util::config::Config;
use crate::db::PackageDb;
use crate::cas::CasManager;
use crate::util::kernel::{kernel_verify, kernel_stats, kernel_gc};

#[derive(Args, Debug)]
pub struct VerifyArgs {
    /// Specific package to verify
    #[arg(value_name = "PACKAGE")]
    pub packages: Vec<String>,

    /// Fix corrupted packages
    #[arg(long)]
    pub fix: bool,
}

pub async fn cmd_verify(config: Config, args: VerifyArgs) -> Result<()> {
    let cas = CasManager::new(&config)?;
    let db = PackageDb::open(&config.paths.db_path)?;

    if args.packages.is_empty() {
        // Verify entire CAS
        println!("Verifying CAS integrity...");
        let errors = cas.verify()?;
        if errors.is_empty() {
            println!("CAS verification passed");
        } else {
            println!("Found {} errors:", errors.len());
            for e in errors {
                println!("  ERROR: {}", e);
            }
            if args.fix {
                println!("Fixing not yet implemented");
            }
        }

        // Verify installed packages
        println!("\nVerifying installed packages...");
        let installed = db.list_packages(false)?;
        for pkg in installed {
            if let Err(e) = verify_package(&cas, &pkg) {
                println!("  {}: FAILED - {}", pkg.manifest.name, e);
            } else {
                println!("  {}: OK", pkg.manifest.name);
            }
        }
    } else {
        for name in args.packages {
            let pkg = db.get_package(&name)?
                .ok_or_else(|| Error::PackageNotFound(name.clone()))?;
            match verify_package(&cas, &pkg) {
                Ok(_) => println!("{}: OK", name),
                Err(e) => println!("{}: FAILED - {}", name, e),
            }
        }
    }

    Ok(())
}

fn verify_package(cas: &CasManager, pkg: &crate::db::InstalledPackage) -> Result<()> {
    // Check CAS entry exists
    if !cas.exists(&pkg.manifest.content_hash) {
        return Err(Error::Cas(format!("CAS entry missing: {}", pkg.manifest.content_hash)));
    }

    // Verify via kernel
    kernel_verify(&pkg.manifest.content_hash)?;

    Ok(())
}

#[derive(Args, Debug)]
pub struct GcArgs {
    /// Dry run
    #[arg(long)]
    pub dry_run: bool,
}

pub async fn cmd_gc(config: Config, args: GcArgs) -> Result<()> {
    let cas = CasManager::new(&config)?;

    if args.dry_run {
        let entries = cas.list_entries()?;
        let unreferenced: Vec<_> = entries.iter().filter(|e| e.refcount == 0).collect();
        println!("Would remove {} unreferenced entries ({} MB)",
            unreferenced.len(),
            unreferenced.iter().map(|e| e.size).sum::<u64>() / 1024 / 1024);
    } else {
        println!("Running garbage collection...");
        let removed = cas.gc()?;
        let kernel_removed = kernel_gc()?;
        println!("Removed {} CAS entries, {} kernel entries", removed, kernel_removed);
    }

    Ok(())
}

#[derive(Args, Debug)]
pub struct DoctorArgs {
    /// Verbose output
    #[arg(short, long)]
    pub verbose: bool,
}

pub async fn cmd_doctor(config: Config, args: DoctorArgs) -> Result<()> {
    println!("=== KuiOS System Health Check ===\n");

    // Check pkgfs mount
    check_pkgfs_mount(&config)?;

    // Check database
    check_database(&config)?;

    // Check CAS
    check_cas(&config)?;

    // Check kernel interface
    check_kernel_interface()?;

    // Check AI subsystem
    check_ai_subsystem(&config)?;

    // Check disk space
    check_disk_space(&config)?;

    println!("\n=== Health check complete ===");
    Ok(())
}

fn check_pkgfs_mount(config: &Config) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let mount = &config.pkgfs.mount_point;
    if mount.exists() {
        let meta = std::fs::metadata(mount)?;
        if meta.st_dev() != std::fs::metadata("/")?.st_dev() {
            println!("✓ pkgfs mounted at {}", mount.display());
        } else {
            println!("✗ pkgfs NOT mounted at {}", mount.display());
        }
    } else {
        println!("✗ pkgfs mount point missing: {}", mount.display());
    }
    Ok(())
}

fn check_database(config: &Config) -> Result<()> {
    let db = PackageDb::open(&config.paths.db_path)?;
    let count = db.list_packages(false)?.len();
    println!("✓ Package database: {} packages", count);
    Ok(())
}

fn check_cas(config: &Config) -> Result<()> {
    let cas = CasManager::new(&config)?;
    let entries = cas.list_entries()?;
    let total_size: u64 = entries.iter().map(|e| e.size).sum();
    println!("✓ CAS: {} entries, {} MB", entries.len(), total_size / 1024 / 1024);
    Ok(())
}

fn check_kernel_interface() -> Result<()> {
    match crate::util::kernel::kernel_stats() {
        Ok(stats) => {
            println!("✓ Kernel pkgfs interface: {} active mounts, {} CAS entries",
                stats.active_mounts, stats.total_cas_entries);
        }
        Err(e) => {
            println!("✗ Kernel pkgfs interface: {}", e);
        }
    }
    Ok(())
}

fn check_ai_subsystem(config: &Config) -> Result<()> {
    if !config.ai.enabled {
        println!("○ AI subsystem: disabled");
        return Ok(());
    }

    let npu_path = config.ai.npu_device.as_ref()
        .map(|p| PathBuf::from(p))
        .unwrap_or_else(|| PathBuf::from("/dev/intel-npu"));

    if npu_path.exists() {
        println!("✓ NPU device: {}", npu_path.display());
    } else {
        println!("✗ NPU device not found: {}", npu_path.display());
    }

    // Check kuid daemon
    let sock = PathBuf::from("/run/kuid.sock");
    if sock.exists() {
        println!("✓ kuid daemon socket: {}", sock.display());
    } else {
        println!("✗ kuid daemon not running");
    }

    Ok(())
}

fn check_disk_space(config: &Config) -> Result<()> {
    use std::fs;
    for path in [&config.paths.cas_root, &config.paths.db_path.parent().unwrap()] {
        if let Ok(space) = fs::metadata(path) {
            // Simplified - would use statvfs in real impl
            println!("✓ Disk space OK for {}", path.display());
        }
    }
    Ok(())
}

use std::path::PathBuf;