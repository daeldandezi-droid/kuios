//! Kernel interface for pkgfs operations

use std::fs::File;
use std::os::unix::io::AsRawFd;
use std::path::Path;
use nix::fcntl::OFlag;
use nix::sys::stat::Mode;
use crate::error::{Error, Result};
use crate::package::manifest::Manifest;

// IOCTL definitions (must match kernel)
const PKGFS_IOC_MAGIC: u8 = b'K';

const PKGFS_IOC_INSTALL: u32 = nix::request_code_write!(PKGFS_IOC_MAGIC, 1, std::mem::size_of::<PkgfsIocInstall>() as u32);
const PKGFS_IOC_REMOVE: u32 = nix::request_code_write!(PKGFS_IOC_MAGIC, 2, std::mem::size_of::<PkgfsIocRemove>() as u32);
const PKGFS_IOC_ACTIVATE: u32 = nix::request_code_write!(PKGFS_IOC_MAGIC, 3, std::mem::size_of::<PkgfsIocActivate>() as u32);
const PKGFS_IOC_LIST: u32 = nix::request_code_read!(PKGFS_IOC_MAGIC, 4, std::mem::size_of::<PkgfsIocList>() as u32);
const PKGFS_IOC_STATS: u32 = nix::request_code_read!(PKGFS_IOC_MAGIC, 5, std::mem::size_of::<PkgfsIocStats>() as u32);
const PKGFS_IOC_GC: u32 = nix::request_code_none!(PKGFS_IOC_MAGIC, 6);
const PKGFS_IOC_VERIFY: u32 = nix::request_code_write!(PKGFS_IOC_MAGIC, 7, std::mem::size_of::<PkgfsIocVerify>() as u32);

#[repr(C)]
#[derive(Debug, Default)]
struct PkgfsIocInstall {
    cas_path: [u8; 4096],
    manifest_json: [u8; 4096],
    flags: u64,
    out_mount_id: i32,
}

#[repr(C)]
#[derive(Debug, Default)]
struct PkgfsIocRemove {
    mount_id: i32,
    flags: u64,
}

#[repr(C)]
#[derive(Debug, Default)]
struct PkgfsIocActivate {
    mount_id: i32,
    activate: u8,
    _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Default)]
struct PkgfsIocList {
    max_entries: u32,
    count: u32,
    entries_ptr: u64,  // User pointer
}

#[repr(C)]
#[derive(Debug, Default)]
struct PkgfsIocStats {
    total_cas_entries: u64,
    total_cas_bytes: u64,
    active_mounts: u64,
    cache_hits: u64,
    cache_misses: u64,
    merge_files: u64,
    merge_dirs: u64,
}

#[repr(C)]
#[derive(Debug, Default)]
struct PkgfsIocVerify {
    content_hash: [u8; 65],
    valid: u8,
    _pad: [u8; 7],
}

/// Open pkgfs device/control file
fn open_pkgfs() -> Result<File> {
    let paths = [
        "/dev/pkgfs",
        "/mnt/kui/pkg/.pkgfsctl",
        "/sys/fs/pkgfs/control",
    ];

    for path in paths {
        if Path::new(path).exists() {
            return File::options()
                .read(true)
                .write(true)
                .open(path)
                .map_err(|e| Error::KernelInterface(format!("Failed to open {}: {}", path, e)));
        }
    }

    Err(Error::KernelInterface("pkgfs control file not found".to_string()))
}

/// Install package via kernel ioctl
pub fn kernel_install(kpkg_path: &Path, manifest: &Manifest, no_merge: bool) -> Result<i32> {
    let mut file = open_pkgfs()?;
    let fd = file.as_raw_fd();

    let mut ioc = PkgfsIocInstall::default();

    // Copy paths
    let path_str = kpkg_path.to_string_lossy();
    let path_bytes = path_str.as_bytes();
    let len = path_bytes.len().min(ioc.cas_path.len() - 1);
    ioc.cas_path[..len].copy_from_slice(&path_bytes[..len]);

    // Serialize manifest
    let manifest_json = serde_json::to_string(manifest)
        .map_err(|e| Error::KernelInterface(format!("Failed to serialize manifest: {}", e)))?;
    let json_bytes = manifest_json.as_bytes();
    let len = json_bytes.len().min(ioc.manifest_json.len() - 1);
    ioc.manifest_json[..len].copy_from_slice(&json_bytes[..len]);

    ioc.flags = if no_merge { 1 } else { 0 };

    // Execute ioctl
    unsafe {
        let ret = nix::libc::ioctl(fd, PKGFS_IOC_INSTALL as _, &mut ioc);
        if ret < 0 {
            return Err(Error::KernelInterface(format!("IOCTL_INSTALL failed: {}", std::io::Error::last_os_error())));
        }
    }

    Ok(ioc.out_mount_id)
}

/// Remove package via kernel ioctl
pub fn kernel_remove(mount_id: i32, force: bool, keep_cas: bool) -> Result<()> {
    let mut file = open_pkgfs()?;
    let fd = file.as_raw_fd();

    let mut ioc = PkgfsIocRemove {
        mount_id,
        flags: (if force { 1 } else { 0 }) | (if keep_cas { 2 } else { 0 }),
    };

    unsafe {
        let ret = nix::libc::ioctl(fd, PKGFS_IOC_REMOVE as _, &mut ioc);
        if ret < 0 {
            return Err(Error::KernelInterface(format!("IOCTL_REMOVE failed: {}", std::io::Error::last_os_error())));
        }
    }

    Ok(())
}

/// Activate/deactivate package
pub fn kernel_activate(mount_id: i32, activate: bool) -> Result<()> {
    let mut file = open_pkgfs()?;
    let fd = file.as_raw_fd();

    let mut ioc = PkgfsIocActivate {
        mount_id,
        activate: activate as u8,
        _pad: [0; 3],
    };

    unsafe {
        let ret = nix::libc::ioctl(fd, PKGFS_IOC_ACTIVATE as _, &mut ioc);
        if ret < 0 {
            return Err(Error::KernelInterface(format!("IOCTL_ACTIVATE failed: {}", std::io::Error::last_os_error())));
        }
    }

    Ok(())
}

/// List installed packages
pub fn kernel_list(max_entries: u32) -> Result<Vec<InstalledPackageInfo>> {
    let mut file = open_pkgfs()?;
    let fd = file.as_raw_fd();

    let mut ioc = PkgfsIocList {
        max_entries,
        count: 0,
        entries_ptr: 0,
    };

    // First call to get count
    unsafe {
        let ret = nix::libc::ioctl(fd, PKGFS_IOC_LIST as _, &mut ioc);
        if ret < 0 {
            return Err(Error::KernelInterface(format!("IOCTL_LIST failed: {}", std::io::Error::last_os_error())));
        }
    }

    if ioc.count == 0 {
        return Ok(Vec::new());
    }

    // Allocate buffer and call again
    let mut entries = vec![KernelManifest::default(); ioc.count as usize];
    ioc.entries_ptr = entries.as_mut_ptr() as u64;

    unsafe {
        let ret = nix::libc::ioctl(fd, PKGFS_IOC_LIST as _, &mut ioc);
        if ret < 0 {
            return Err(Error::KernelInterface(format!("IOCTL_LIST failed: {}", std::io::Error::last_os_error())));
        }
    }

    // Convert to our types
    Ok(entries.into_iter().map(|k| k.into()).collect())
}

/// Get pkgfs statistics
pub fn kernel_stats() -> Result<PkgfsStats> {
    let mut file = open_pkgfs()?;
    let fd = file.as_raw_fd();

    let mut ioc = PkgfsIocStats::default();

    unsafe {
        let ret = nix::libc::ioctl(fd, PKGFS_IOC_STATS as _, &mut ioc);
        if ret < 0 {
            return Err(Error::KernelInterface(format!("IOCTL_STATS failed: {}", std::io::Error::last_os_error())));
        }
    }

    Ok(PkgfsStats {
        total_cas_entries: ioc.total_cas_entries,
        total_cas_bytes: ioc.total_cas_bytes,
        active_mounts: ioc.active_mounts,
        cache_hits: ioc.cache_hits,
        cache_misses: ioc.cache_misses,
        merge_files: ioc.merge_files,
        merge_dirs: ioc.merge_dirs,
    })
}

/// Garbage collect CAS
pub fn kernel_gc() -> Result<i32> {
    let mut file = open_pkgfs()?;
    let fd = file.as_raw_fd();

    let ret = unsafe { nix::libc::ioctl(fd, PKGFS_IOC_GC as _, 0) };
    if ret < 0 {
        return Err(Error::KernelInterface(format!("IOCTL_GC failed: {}", std::io::Error::last_os_error())));
    }

    Ok(ret)
}

/// Verify CAS entry
pub fn kernel_verify(hash: &str) -> Result<bool> {
    let mut file = open_pkgfs()?;
    let fd = file.as_raw_fd();

    let mut ioc = PkgfsIocVerify::default();
    let hash_bytes = hash.as_bytes();
    let len = hash_bytes.len().min(ioc.content_hash.len() - 1);
    ioc.content_hash[..len].copy_from_slice(&hash_bytes[..len]);

    unsafe {
        let ret = nix::libc::ioctl(fd, PKGFS_IOC_VERIFY as _, &mut ioc);
        if ret < 0 {
            return Err(Error::KernelInterface(format!("IOCTL_VERIFY failed: {}", std::io::Error::last_os_error())));
        }
    }

    Ok(ioc.valid != 0)
}

// Kernel manifest structure (must match kernel)
#[repr(C)]
#[derive(Debug, Default, Clone)]
struct KernelManifest {
    name: [u8; 256],
    version: [u8; 64],
    arch: [u8; 32],
    content_hash: [u8; 65],
    installed_size: u64,
    download_size: u64,
    installed_at: i64,
    flags: u32,
}

#[derive(Debug, Clone)]
pub struct InstalledPackageInfo {
    pub name: String,
    pub version: String,
    pub architecture: String,
    pub content_hash: String,
    pub installed_size: u64,
    pub download_size: u64,
    pub installed_at: i64,
    pub active: bool,
    pub is_model: bool,
    pub is_system: bool,
}

impl From<KernelManifest> for InstalledPackageInfo {
    fn from(k: KernelManifest) -> Self {
        Self {
            name: String::from_utf8_lossy(&k.name).trim_end_matches('\0').to_string(),
            version: String::from_utf8_lossy(&k.version).trim_end_matches('\0').to_string(),
            architecture: String::from_utf8_lossy(&k.arch).trim_end_matches('\0').to_string(),
            content_hash: String::from_utf8_lossy(&k.content_hash).trim_end_matches('\0').to_string(),
            installed_size: k.installed_size,
            download_size: k.download_size,
            installed_at: k.installed_at,
            active: (k.flags & 1) != 0,
            is_model: (k.flags & 2) != 0,
            is_system: (k.flags & 4) != 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PkgfsStats {
    pub total_cas_entries: u64,
    pub total_cas_bytes: u64,
    pub active_mounts: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub merge_files: u64,
    pub merge_dirs: u64,
}