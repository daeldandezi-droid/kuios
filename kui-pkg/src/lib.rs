//! KuiOS Package Manager Library

pub mod commands;
pub mod repo;
pub mod package;
pub mod cas;
pub mod db;
pub mod util;
pub mod error;

// Re-export commonly used types
pub use error::{Error, Result};
pub use util::config::Config;
pub use package::manifest::{Manifest, Dependency, InstalledPackage};
pub use db::PackageDb;
pub use cas::CasManager;
pub use repo::RepoManager;