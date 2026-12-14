//! Package database (SQLite)

use sqlite::Connection;
use std::path::Path;
use crate::error::{Error, Result};
use crate::package::manifest::{Manifest, InstalledPackage, Dependency};

pub struct PackageDb {
    conn: Connection,
}

impl PackageDb {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)
            .map_err(|e| Error::Database(format!("Failed to open database: {}", e)))?;

        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS packages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                version TEXT NOT NULL,
                architecture TEXT NOT NULL,
                manifest_json TEXT NOT NULL,
                content_hash TEXT NOT NULL,
                mount_id INTEGER,
                active BOOLEAN DEFAULT 0,
                install_date INTEGER NOT NULL,
                auto_installed BOOLEAN DEFAULT 0,
                explicit_install BOOLEAN DEFAULT 1,
                UNIQUE(name, version, architecture)
            );

            CREATE INDEX IF NOT EXISTS idx_packages_name ON packages(name);
            CREATE INDEX IF NOT EXISTS idx_packages_active ON packages(active);
            CREATE INDEX IF NOT EXISTS idx_packages_content_hash ON packages(content_hash);

            CREATE TABLE IF NOT EXISTS dependencies (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                package_id INTEGER NOT NULL,
                dep_name TEXT NOT NULL,
                dep_version TEXT,
                dep_architecture TEXT,
                FOREIGN KEY(package_id) REFERENCES packages(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_deps_package ON dependencies(package_id);
            CREATE INDEX IF NOT EXISTS idx_deps_name ON dependencies(dep_name);

            CREATE TABLE IF NOT EXISTS repo_index (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                repo_name TEXT NOT NULL,
                package_name TEXT NOT NULL,
                version TEXT NOT NULL,
                architecture TEXT NOT NULL,
                download_url TEXT NOT NULL,
                download_size INTEGER NOT NULL,
                installed_size INTEGER NOT NULL,
                content_hash TEXT NOT NULL,
                depends_json TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                UNIQUE(repo_name, package_name, version, architecture)
            );

            CREATE INDEX IF NOT EXISTS idx_repo_name ON repo_index(package_name);
            CREATE INDEX IF NOT EXISTS idx_repo_repo ON repo_index(repo_name);

            CREATE TABLE IF NOT EXISTS models (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                package_id INTEGER NOT NULL,
                model_name TEXT NOT NULL,
                format TEXT NOT NULL,
                quantization TEXT NOT NULL,
                context_length INTEGER NOT NULL,
                target_device TEXT NOT NULL,
                memory_mb INTEGER NOT NULL,
                parameter_count TEXT,
                model_family TEXT,
                FOREIGN KEY(package_id) REFERENCES packages(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS transactions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at INTEGER NOT NULL,
                committed_at INTEGER,
                rolled_back_at INTEGER,
                operations_json TEXT NOT NULL
            );
            "#
        ).map_err(|e| Error::Database(format!("Failed to init schema: {}", e)))?;

        Ok(())
    }

    /// Add installed package
    pub fn add_package(&self, pkg: &InstalledPackage) -> Result<i64> {
        let manifest_json = serde_json::to_string(&pkg.manifest)
            .map_err(|e| Error::Database(format!("Failed to serialize manifest: {}", e)))?;

        let mut stmt = self.conn.prepare(
            "INSERT INTO packages (name, version, architecture, manifest_json, content_hash, mount_id, active, install_date, auto_installed, explicit_install)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
        ).map_err(|e| Error::Database(format!("Failed to prepare statement: {}", e)))?;

        stmt.bind((
            1, pkg.manifest.name.as_str(),
            2, pkg.manifest.version.as_str(),
            3, pkg.manifest.architecture.as_str(),
            4, manifest_json.as_str(),
            5, pkg.manifest.content_hash.as_str(),
            6, pkg.mount_id,
            7, pkg.active as i64,
            8, pkg.install_date,
            9, pkg.auto_installed as i64,
            10, pkg.explicit_install as i64,
        )).map_err(|e| Error::Database(format!("Failed to bind params: {}", e)))?;

        while let Ok(_) = stmt.next() {}

        // Insert dependencies
        let pkg_id = self.conn.last_insert_rowid();
        for dep in &pkg.manifest.depends {
            let dep_version = dep.version.as_deref().unwrap_or("");
            let dep_arch = dep.architecture.as_deref().unwrap_or("");
            self.conn.execute(
                "INSERT INTO dependencies (package_id, dep_name, dep_version, dep_architecture) VALUES (?, ?, ?, ?)",
                (pkg_id, dep.name.as_str(), dep_version, dep_arch)
            ).map_err(|e| Error::Database(format!("Failed to insert dependency: {}", e)))?;
        }

        // Insert model info if present
        if let Some(model) = &pkg.manifest.model {
            self.conn.execute(
                "INSERT INTO models (package_id, model_name, format, quantization, context_length, target_device, memory_mb, parameter_count, model_family)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (
                    pkg_id,
                    pkg.manifest.name.as_str(),
                    model.format.as_str(),
                    model.quantization.as_str(),
                    model.context_length as i64,
                    model.target_device.as_str(),
                    model.memory_requirement_mb as i64,
                    model.parameter_count.as_deref().unwrap_or(""),
                    model.model_family.as_deref().unwrap_or(""),
                )
            ).map_err(|e| Error::Database(format!("Failed to insert model: {}", e)))?;
        }

        Ok(pkg_id)
    }

    /// Remove package by ID
    pub fn remove_package(&self, pkg_id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM packages WHERE id = ?", (pkg_id,))
            .map_err(|e| Error::Database(format!("Failed to remove package: {}", e)))?;
        Ok(())
    }

    /// Get installed package by name
    pub fn get_package(&self, name: &str) -> Result<Option<InstalledPackage>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, manifest_json, mount_id, active, install_date, auto_installed, explicit_install
             FROM packages WHERE name = ? ORDER BY version DESC LIMIT 1"
        ).map_err(|e| Error::Database(format!("Failed to prepare statement: {}", e)))?;

        stmt.bind((1, name))
            .map_err(|e| Error::Database(format!("Failed to bind: {}", e)))?;

        if let Ok(sqlite::State::Row) = stmt.next() {
            let manifest_json: String = stmt.read(1);
            let manifest: Manifest = serde_json::from_str(&manifest_json)
                .map_err(|e| Error::Database(format!("Failed to parse manifest: {}", e)))?;

            Ok(Some(InstalledPackage {
                manifest,
                mount_id: stmt.read(2),
                active: stmt.read::<i64, _>(3) != 0,
                install_date: stmt.read(4),
                auto_installed: stmt.read::<i64, _>(5) != 0,
                explicit_install: stmt.read::<i64, _>(6) != 0,
            }))
        } else {
            Ok(None)
        }
    }

    /// List all installed packages
    pub fn list_packages(&self, active_only: bool) -> Result<Vec<InstalledPackage>> {
        let query = if active_only {
            "SELECT id, manifest_json, mount_id, active, install_date, auto_installed, explicit_install FROM packages WHERE active = 1 ORDER BY name"
        } else {
            "SELECT id, manifest_json, mount_id, active, install_date, auto_installed, explicit_install FROM packages ORDER BY name, version DESC"
        };

        let mut stmt = self.conn.prepare(query)
            .map_err(|e| Error::Database(format!("Failed to prepare statement: {}", e)))?;

        let mut packages = Vec::new();
        while let Ok(sqlite::State::Row) = stmt.next() {
            let manifest_json: String = stmt.read(1);
            let manifest: Manifest = serde_json::from_str(&manifest_json)
                .map_err(|e| Error::Database(format!("Failed to parse manifest: {}", e)))?;

            packages.push(InstalledPackage {
                manifest,
                mount_id: stmt.read(2),
                active: stmt.read::<i64, _>(3) != 0,
                install_date: stmt.read(4),
                auto_installed: stmt.read::<i64, _>(5) != 0,
                explicit_install: stmt.read::<i64, _>(6) != 0,
            });
        }

        Ok(packages)
    }

    /// Search packages by name pattern
    pub fn search_packages(&self, pattern: &str) -> Result<Vec<InstalledPackage>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, manifest_json, mount_id, active, install_date, auto_installed, explicit_install
             FROM packages WHERE name LIKE ? ORDER BY name"
        ).map_err(|e| Error::Database(format!("Failed to prepare statement: {}", e)))?;

        let pattern = format!("%{}%", pattern);
        stmt.bind((1, pattern.as_str()))
            .map_err(|e| Error::Database(format!("Failed to bind: {}", e)))?;

        let mut packages = Vec::new();
        while let Ok(sqlite::State::Row) = stmt.next() {
            let manifest_json: String = stmt.read(1);
            let manifest: Manifest = serde_json::from_str(&manifest_json)
                .map_err(|e| Error::Database(format!("Failed to parse manifest: {}", e)))?;

            packages.push(InstalledPackage {
                manifest,
                mount_id: stmt.read(2),
                active: stmt.read::<i64, _>(3) != 0,
                install_date: stmt.read(4),
                auto_installed: stmt.read::<i64, _>(5) != 0,
                explicit_install: stmt.read::<i64, _>(6) != 0,
            });
        }

        Ok(packages)
    }

    /// Update package activation status
    pub fn set_active(&self, name: &str, version: &str, active: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE packages SET active = ? WHERE name = ? AND version = ?",
            (active as i64, name, version)
        ).map_err(|e| Error::Database(format!("Failed to update active status: {}", e)))?;
        Ok(())
    }

    /// Get package dependencies
    pub fn get_dependencies(&self, pkg_id: i64) -> Result<Vec<Dependency>> {
        let mut stmt = self.conn.prepare(
            "SELECT dep_name, dep_version, dep_architecture FROM dependencies WHERE package_id = ?"
        ).map_err(|e| Error::Database(format!("Failed to prepare statement: {}", e)))?;

        stmt.bind((1, pkg_id))
            .map_err(|e| Error::Database(format!("Failed to bind: {}", e)))?;

        let mut deps = Vec::new();
        while let Ok(sqlite::State::Row) = stmt.next() {
            deps.push(Dependency {
                name: stmt.read(0),
                version: {
                    let v: String = stmt.read(1);
                    if v.is_empty() { None } else { Some(v) }
                },
                architecture: {
                    let a: String = stmt.read(2);
                    if a.is_empty() { None } else { Some(a) }
                },
            });
        }

        Ok(deps)
    }

    /// Check if package is installed
    pub fn is_installed(&self, name: &str, version: Option<&str>) -> Result<bool> {
        let query = if let Some(v) = version {
            "SELECT 1 FROM packages WHERE name = ? AND version = ?"
        } else {
            "SELECT 1 FROM packages WHERE name = ?"
        };

        let mut stmt = self.conn.prepare(query)
            .map_err(|e| Error::Database(format!("Failed to prepare statement: {}", e)))?;

        if let Some(v) = version {
            stmt.bind((1, name, v))
        } else {
            stmt.bind((1, name))
        }.map_err(|e| Error::Database(format!("Failed to bind: {}", e)))?;

        Ok(matches!(stmt.next(), Ok(sqlite::State::Row)))
    }

    /// Add repo index entry
    pub fn add_repo_index(&self, repo: &str, name: &str, version: &str, arch: &str,
                          url: &str, download_size: u64, installed_size: u64,
                          content_hash: &str, depends: &[Dependency]) -> Result<()> {
        let depends_json = serde_json::to_string(depends)
            .map_err(|e| Error::Database(format!("Failed to serialize deps: {}", e)))?;

        self.conn.execute(
            "INSERT OR REPLACE INTO repo_index (repo_name, package_name, version, architecture, download_url, download_size, installed_size, content_hash, depends_json, timestamp)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            (repo, name, version, arch, url, download_size as i64, installed_size as i64, content_hash, depends_json, chrono::Utc::now().timestamp())
        ).map_err(|e| Error::Database(format!("Failed to insert repo index: {}", e)))?;

        Ok(())
    }

    /// Search repo index
    pub fn search_repo(&self, pattern: &str) -> Result<Vec<RepoPackage>> {
        let mut stmt = self.conn.prepare(
            "SELECT repo_name, package_name, version, architecture, download_url, download_size, installed_size, content_hash, depends_json
             FROM repo_index WHERE package_name LIKE ? ORDER BY repo_name, package_name"
        ).map_err(|e| Error::Database(format!("Failed to prepare statement: {}", e)))?;

        let pattern = format!("%{}%", pattern);
        stmt.bind((1, pattern.as_str()))
            .map_err(|e| Error::Database(format!("Failed to bind: {}", e)))?;

        let mut packages = Vec::new();
        while let Ok(sqlite::State::Row) = stmt.next() {
            let depends_json: String = stmt.read(8);
            let depends: Vec<Dependency> = serde_json::from_str(&depends_json)
                .unwrap_or_default();

            packages.push(RepoPackage {
                repo_name: stmt.read(0),
                name: stmt.read(1),
                version: stmt.read(2),
                architecture: stmt.read(3),
                download_url: stmt.read(4),
                download_size: stmt.read::<i64, _>(5) as u64,
                installed_size: stmt.read::<i64, _>(6) as u64,
                content_hash: stmt.read(7),
                depends,
            });
        }

        Ok(packages)
    }

    /// Clear repo index for a repository
    pub fn clear_repo_index(&self, repo: &str) -> Result<()> {
        self.conn.execute("DELETE FROM repo_index WHERE repo_name = ?", (repo,))
            .map_err(|e| Error::Database(format!("Failed to clear repo index: {}", e)))?;
        Ok(())
    }

    /// Begin transaction
    pub fn begin_transaction(&self) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO transactions (created_at, operations_json) VALUES (?, '[]')",
            (chrono::Utc::now().timestamp(),)
        ).map_err(|e| Error::Database(format!("Failed to begin transaction: {}", e)))?;

        Ok(self.conn.last_insert_rowid())
    }

    /// Commit transaction
    pub fn commit_transaction(&self, tx_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE transactions SET committed_at = ? WHERE id = ?",
            (chrono::Utc::now().timestamp(), tx_id)
        ).map_err(|e| Error::Database(format!("Failed to commit transaction: {}", e)))?;
        Ok(())
    }

    /// Rollback transaction
    pub fn rollback_transaction(&self, tx_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE transactions SET rolled_back_at = ? WHERE id = ?",
            (chrono::Utc::now().timestamp(), tx_id)
        ).map_err(|e| Error::Database(format!("Failed to rollback transaction: {}", e)))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoPackage {
    pub repo_name: String,
    pub name: String,
    pub version: String,
    pub architecture: String,
    pub download_url: String,
    pub download_size: u64,
    pub installed_size: u64,
    pub content_hash: String,
    pub depends: Vec<Dependency>,
}