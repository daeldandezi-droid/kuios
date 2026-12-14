//! Content-Addressable Store (CAS) management

use std::path::{Path, PathBuf};
use std::fs;
use sha2::{Sha256, Digest};
use hex;
use crate::error::{Error, Result};
use crate::util::config::Config;

/// CAS entry metadata
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CasEntry {
    pub hash: String,           // sha256 hex
    pub size: u64,
    pub refcount: u32,
    pub created_at: i64,
    pub last_accessed: i64,
    pub file_type: CasFileType,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum CasFileType {
    ErofsImage,
    ModelBlob,
    Other,
}

/// CAS manager
pub struct CasManager {
    root: PathBuf,
    index_path: PathBuf,
}

impl CasManager {
    pub fn new(config: &Config) -> Result<Self> {
        let root = config.paths.cas_root.clone();
        let index_path = root.join("index.json");

        fs::create_dir_all(&root)
            .map_err(|e| Error::Cas(format!("Failed to create CAS root: {}", e)))?;

        Ok(Self { root, index_path })
    }

    /// Compute SHA256 of a file
    pub fn hash_file(path: &Path) -> Result<String> {
        let mut file = fs::File::open(path)
            .map_err(|e| Error::Cas(format!("Failed to open file: {}", e)))?;

        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 64 * 1024];

        loop {
            let n = std::io::Read::read(&mut file, &mut buffer)
                .map_err(|e| Error::Cas(format!("Failed to read file: {}", e)))?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }

        Ok(hex::encode(hasher.finalize()))
    }

    /// Compute SHA256 of bytes
    pub fn hash_bytes(data: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(data);
        hex::encode(hasher.finalize())
    }

    /// Get CAS path for a hash
    pub fn cas_path(&self, hash: &str) -> PathBuf {
        // Shard by first 2 chars: cas/ab/cdef...
        let (prefix, rest) = hash.split_at(2);
        self.root.join("blobs").join(prefix).join(rest)
    }

    /// Get CAS metadata path
    pub fn meta_path(&self, hash: &str) -> PathBuf {
        let path = self.cas_path(hash);
        path.with_extension("meta.json")
    }

    /// Check if hash exists in CAS
    pub fn exists(&self, hash: &str) -> bool {
        self.cas_path(hash).exists()
    }

    /// Add file to CAS
    pub fn add_file(&self, src: &Path, hash: &str, file_type: CasFileType) -> Result<()> {
        let dest = self.cas_path(hash);
        let meta = self.meta_path(hash);

        // Create parent directories
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| Error::Cas(format!("Failed to create CAS dir: {}", e)))?;
        }

        // Copy file (or hardlink if on same filesystem)
        fs::copy(src, &dest)
            .map_err(|e| Error::Cas(format!("Failed to copy to CAS: {}", e)))?;

        // Write metadata
        let entry = CasEntry {
            hash: hash.to_string(),
            size: fs::metadata(&dest).map_err(|e| Error::Cas(e.to_string()))?.len(),
            refcount: 1,
            created_at: chrono::Utc::now().timestamp(),
            last_accessed: chrono::Utc::now().timestamp(),
            file_type,
        };

        let meta_json = serde_json::to_string_pretty(&entry)
            .map_err(|e| Error::Cas(format!("Failed to serialize meta: {}", e)))?;
        fs::write(&meta, meta_json)
            .map_err(|e| Error::Cas(format!("Failed to write meta: {}", e)))?;

        Ok(())
    }

    /// Add bytes to CAS
    pub fn add_bytes(&self, data: &[u8], file_type: CasFileType) -> Result<String> {
        let hash = Self::hash_bytes(data);
        let dest = self.cas_path(&hash);
        let meta = self.meta_path(&hash);

        if dest.exists() {
            // Already exists, increment refcount
            self.increment_refcount(&hash)?;
            return Ok(hash);
        }

        // Create parent directories
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| Error::Cas(format!("Failed to create CAS dir: {}", e)))?;
        }

        // Write data
        fs::write(&dest, data)
            .map_err(|e| Error::Cas(format!("Failed to write to CAS: {}", e)))?;

        // Write metadata
        let entry = CasEntry {
            hash: hash.clone(),
            size: data.len() as u64,
            refcount: 1,
            created_at: chrono::Utc::now().timestamp(),
            last_accessed: chrono::Utc::now().timestamp(),
            file_type,
        };

        let meta_json = serde_json::to_string_pretty(&entry)
            .map_err(|e| Error::Cas(format!("Failed to serialize meta: {}", e)))?;
        fs::write(&meta, meta_json)
            .map_err(|e| Error::Cas(format!("Failed to write meta: {}", e)))?;

        Ok(hash)
    }

    /// Increment reference count
    pub fn increment_refcount(&self, hash: &str) -> Result<()> {
        let meta = self.meta_path(hash);
        if !meta.exists() {
            return Err(Error::Cas("CAS entry not found".to_string()));
        }

        let content = fs::read_to_string(&meta)
            .map_err(|e| Error::Cas(format!("Failed to read meta: {}", e)))?;
        let mut entry: CasEntry = serde_json::from_str(&content)
            .map_err(|e| Error::Cas(format!("Failed to parse meta: {}", e)))?;

        entry.refcount += 1;
        entry.last_accessed = chrono::Utc::now().timestamp();

        let meta_json = serde_json::to_string_pretty(&entry)
            .map_err(|e| Error::Cas(format!("Failed to serialize meta: {}", e)))?;
        fs::write(&meta, meta_json)
            .map_err(|e| Error::Cas(format!("Failed to write meta: {}", e)))?;

        Ok(())
    }

    /// Decrement reference count, remove if zero
    pub fn decrement_refcount(&self, hash: &str) -> Result<bool> {
        let meta = self.meta_path(hash);
        if !meta.exists() {
            return Ok(false);
        }

        let content = fs::read_to_string(&meta)
            .map_err(|e| Error::Cas(format!("Failed to read meta: {}", e)))?;
        let mut entry: CasEntry = serde_json::from_str(&content)
            .map_err(|e| Error::Cas(format!("Failed to parse meta: {}", e)))?;

        if entry.refcount == 0 {
            return Ok(false);
        }

        entry.refcount -= 1;

        if entry.refcount == 0 {
            // Remove files
            let data_path = self.cas_path(hash);
            let _ = fs::remove_file(&data_path);
            let _ = fs::remove_file(&meta);
            return Ok(true);
        }

        let meta_json = serde_json::to_string_pretty(&entry)
            .map_err(|e| Error::Cas(format!("Failed to serialize meta: {}", e)))?;
        fs::write(&meta, meta_json)
            .map_err(|e| Error::Cas(format!("Failed to write meta: {}", e)))?;

        Ok(false)
    }

    /// Get CAS entry metadata
    pub fn get_entry(&self, hash: &str) -> Result<Option<CasEntry>> {
        let meta = self.meta_path(hash);
        if !meta.exists() {
            return Ok(None);
        }

        let content = fs::read_to_string(&meta)
            .map_err(|e| Error::Cas(format!("Failed to read meta: {}", e)))?;
        let entry: CasEntry = serde_json::from_str(&content)
            .map_err(|e| Error::Cas(format!("Failed to parse meta: {}", e)))?;

        Ok(Some(entry))
    }

    /// List all CAS entries
    pub fn list_entries(&self) -> Result<Vec<CasEntry>> {
        let blobs_dir = self.root.join("blobs");
        if !blobs_dir.exists() {
            return Ok(Vec::new());
        }

        let mut entries = Vec::new();
        for prefix_entry in fs::read_dir(&blobs_dir)
            .map_err(|e| Error::Cas(format!("Failed to read blobs dir: {}", e)))? {
            let prefix_entry = prefix_entry.map_err(|e| Error::Cas(e.to_string()))?;
            if !prefix_entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
                continue;
            }

            for hash_entry in fs::read_dir(prefix_entry.path())
                .map_err(|e| Error::Cas(format!("Failed to read hash dir: {}", e)))? {
                let hash_entry = hash_entry.map_err(|e| Error::Cas(e.to_string()))?;
                if hash_entry.file_name().to_string_lossy().ends_with(".meta.json") {
                    continue;
                }

                let hash = format!("{}{}", prefix_entry.file_name().to_string_lossy(), hash_entry.file_name().to_string_lossy());
                if let Ok(Some(entry)) = self.get_entry(&hash) {
                    entries.push(entry);
                }
            }
        }

        Ok(entries)
    }

    /// Garbage collect unreferenced entries
    pub fn gc(&self) -> Result<usize> {
        let mut removed = 0;
        let entries = self.list_entries()?;

        for entry in entries {
            if entry.refcount == 0 {
                let data_path = self.cas_path(&entry.hash);
                let meta_path = self.meta_path(&entry.hash);
                let _ = fs::remove_file(&data_path);
                let _ = fs::remove_file(&meta_path);
                removed += 1;
            }
        }

        Ok(removed)
    }

    /// Verify CAS integrity
    pub fn verify(&self) -> Result<Vec<String>> {
        let mut errors = Vec::new();
        let entries = self.list_entries()?;

        for entry in entries {
            let data_path = self.cas_path(&entry.hash);
            if !data_path.exists() {
                errors.push(format!("Missing data file for {}", entry.hash));
                continue;
            }

            let computed_hash = Self::hash_file(&data_path)?;
            if computed_hash != entry.hash {
                errors.push(format!("Hash mismatch for {}: expected {}, got {}", entry.hash, entry.hash, computed_hash));
            }

            let metadata = fs::metadata(&data_path)
                .map_err(|e| Error::Cas(e.to_string()))?;
            if metadata.len() != entry.size {
                errors.push(format!("Size mismatch for {}: expected {}, got {}", entry.hash, entry.size, metadata.len()));
            }
        }

        Ok(errors)
    }

    /// Get total CAS size
    pub fn total_size(&self) -> Result<u64> {
        let entries = self.list_entries()?;
        Ok(entries.iter().map(|e| e.size).sum())
    }
}