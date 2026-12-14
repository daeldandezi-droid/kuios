//! Package repository management

use std::path::Path;
use reqwest::blocking::Client;
use crate::error::{Error, Result};
use crate::util::config::{Config, RepoConfig};
use crate::package::manifest::{Manifest, Dependency};
use crate::db::PackageDb;
use crate::cas::CasManager;

pub struct RepoManager {
    config: Config,
    client: Client,
}

impl RepoManager {
    pub fn new(config: Config) -> Result<Self> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(config.network.timeout_seconds))
            .user_agent(&config.network.user_agent)
            .build()
            .map_err(|e| Error::Repository(format!("Failed to create HTTP client: {}", e)))?;

        Ok(Self { config, client })
    }

    /// Fetch and parse repository index
    pub fn fetch_index(&self, repo: &RepoConfig) -> Result<RepoIndex> {
        let url = format!("{}/index.json.zst", repo.url.trim_end_matches('/'));
        let resp = self.client.get(&url).send()
            .map_err(|e| Error::Repository(format!("Failed to fetch index: {}", e)))?;

        if !resp.status().is_success() {
            return Err(Error::Repository(format!("Index fetch failed: {}", resp.status())));
        }

        let compressed = resp.bytes()
            .map_err(|e| Error::Repository(format!("Failed to read response: {}", e)))?;

        // Decompress zstd
        let decompressed = zstd::decode_all(&compressed[..])
            .map_err(|e| Error::Repository(format!("Failed to decompress index: {}", e)))?;

        let index: RepoIndex = serde_json::from_slice(&decompressed)
            .map_err(|e| Error::Repository(format!("Failed to parse index: {}", e)))?;

        Ok(index)
    }

    /// Download package from repository
    pub fn download_package(&self, repo: &RepoConfig, pkg: &RepoPackage, dest: &Path) -> Result<()> {
        let resp = self.client.get(&pkg.download_url).send()
            .map_err(|e| Error::Repository(format!("Failed to download package: {}", e)))?;

        if !resp.status().is_success() {
            return Err(Error::Repository(format!("Download failed: {}", resp.status())));
        }

        let content = resp.bytes()
            .map_err(|e| Error::Repository(format!("Failed to read download: {}", e)))?;

        std::fs::write(dest, &content)
            .map_err(|e| Error::Repository(format!("Failed to write package: {}", e)))?;

        // Verify hash
        let computed = CasManager::hash_file(dest)?;
        if computed != pkg.content_hash {
            std::fs::remove_file(dest).ok();
            return Err(Error::Repository("Package hash mismatch".to_string()));
        }

        Ok(())
    }

    /// Sync all enabled repositories
    pub fn sync_all(&self, db: &PackageDb) -> Result<()> {
        for repo in self.config.enabled_repos() {
            self.sync_repo(repo, db)?;
        }
        Ok(())
    }

    /// Sync single repository
    pub fn sync_repo(&self, repo: &RepoConfig, db: &PackageDb) -> Result<()> {
        println!("Syncing repository: {}", repo.name);

        let index = self.fetch_index(repo)?;
        db.clear_repo_index(&repo.name)?;

        for pkg in index.packages {
            let depends: Vec<Dependency> = pkg.depends.iter()
                .filter_map(|d| Dependency::parse(d).ok())
                .collect();

            db.add_repo_index(
                &repo.name,
                &pkg.name,
                &pkg.version,
                &pkg.architecture,
                &pkg.download_url,
                pkg.download_size,
                pkg.installed_size,
                &pkg.content_hash,
                &depends,
            )?;
        }

        println!("  Indexed {} packages", index.packages.len());
        Ok(())
    }

    /// Search across all repositories
    pub fn search(&self, db: &PackageDb, query: &str) -> Result<Vec<RepoPackage>> {
        db.search_repo(query)
    }

    /// Get package info from repository
    pub fn get_package_info(&self, db: &PackageDb, name: &str) -> Result<Option<RepoPackage>> {
        let results = db.search_repo(name)?;
        Ok(results.into_iter().find(|p| p.name == name))
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct RepoIndex {
    pub version: u32,
    pub timestamp: i64,
    pub packages: Vec<RepoPackage>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct RepoPackage {
    pub name: String,
    pub version: String,
    pub architecture: String,
    pub summary: String,
    pub download_url: String,
    pub download_size: u64,
    pub installed_size: u64,
    pub content_hash: String,
    pub depends: Vec<String>,  // Raw dependency strings
}