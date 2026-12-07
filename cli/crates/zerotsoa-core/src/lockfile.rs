use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use similar::TextDiff;
use thiserror::Error;

use crate::deploy::{DeployStrategy, atomic_write_bytes, hash_file_blake3};
use crate::paths::ZeroTsoaPaths;

#[derive(Debug, Error)]
pub enum LockfileError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("toml parse error: {0}")]
    TomlDe(#[from] toml::de::Error),
    #[error("toml encode error: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("deploy error: {0}")]
    Deploy(#[from] crate::deploy::DeployError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lockfile {
    pub version: u32,
    #[serde(default)]
    pub entries: BTreeMap<String, LockedEntry>,
}

impl Default for Lockfile {
    fn default() -> Self {
        Self {
            version: 1,
            entries: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockedEntry {
    pub repo: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub tier: u8,
    pub strategy: DeployStrategy,
    pub last_tx: String,
    #[serde(default)]
    pub packages_added: Vec<String>,
    #[serde(default)]
    pub files: BTreeMap<String, LockedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockedFile {
    pub blake3: String,
    pub mode: u32,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_rel: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DriftState {
    Clean,
    Modified,
    Missing,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileDrift {
    pub rel_path: String,
    pub state: DriftState,
    pub expected_blake3: String,
    pub actual_blake3: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZerotsoaBundle {
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<BundleEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleEntry {
    pub id: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub strategy: DeployStrategy,
}

impl Lockfile {
    pub fn load(paths: &ZeroTsoaPaths) -> Result<Self, LockfileError> {
        let file = paths.lock_file();
        if !file.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(file)?;
        Ok(toml::from_str(&text)?)
    }

    pub fn save(&self, paths: &ZeroTsoaPaths) -> Result<(), LockfileError> {
        let encoded = toml::to_string_pretty(self)?;
        atomic_write_bytes(&paths.lock_file(), encoded.as_bytes(), 0o600)?;
        Ok(())
    }

    pub fn export_bundle(&self) -> Result<String, LockfileError> {
        let entries = self
            .entries
            .iter()
            .map(|(id, e)| BundleEntry {
                id: id.clone(),
                git_ref: e.git_ref.clone(),
                strategy: e.strategy,
            })
            .collect();
        let bundle = ZerotsoaBundle {
            version: 1,
            entries,
        };
        Ok(toml::to_string_pretty(&bundle)?)
    }
}

pub fn parse_bundle(toml_text: &str) -> Result<ZerotsoaBundle, LockfileError> {
    Ok(toml::from_str(toml_text)?)
}

/// Compare every managed file in `entry` against the live file under `$HOME`.
pub fn check_entry_drift(paths: &ZeroTsoaPaths, entry: &LockedEntry) -> Vec<FileDrift> {
    let mut out = Vec::new();
    for (rel, locked) in &entry.files {
        let live = paths.home.join(rel);
        if fs::symlink_metadata(&live).is_err() {
            out.push(FileDrift {
                rel_path: rel.clone(),
                state: DriftState::Missing,
                expected_blake3: locked.blake3.clone(),
                actual_blake3: None,
            });
            continue;
        }
        match hash_file_blake3(&live) {
            Ok(actual) if actual == locked.blake3 => out.push(FileDrift {
                rel_path: rel.clone(),
                state: DriftState::Clean,
                expected_blake3: locked.blake3.clone(),
                actual_blake3: Some(actual),
            }),
            Ok(actual) => out.push(FileDrift {
                rel_path: rel.clone(),
                state: DriftState::Modified,
                expected_blake3: locked.blake3.clone(),
                actual_blake3: Some(actual),
            }),
            Err(_) => out.push(FileDrift {
                rel_path: rel.clone(),
                state: DriftState::Missing,
                expected_blake3: locked.blake3.clone(),
                actual_blake3: None,
            }),
        }
    }
    out
}

/// Generate a standard unified diff between two text snapshots using `similar`.
pub fn unified_diff(old_label: &str, old_text: &str, new_label: &str, new_text: &str) -> String {
    TextDiff::from_lines(old_text, new_text)
        .unified_diff()
        .context_radius(3)
        .header(old_label, new_label)
        .to_string()
}

/// Compute unified diffs for all modified text files in one locked entry compared to its
/// unpacked package store directory.
pub fn diff_entry_against_store(
    paths: &ZeroTsoaPaths,
    id: &str,
    entry: &LockedEntry,
) -> Vec<(String, String)> {
    let pkg_root = paths.packages_dir().join(id).join(&entry.git_ref);
    let mut diffs = Vec::new();

    for drift in check_entry_drift(paths, entry) {
        if drift.state != DriftState::Modified {
            continue;
        }
        let live_path = paths.home.join(&drift.rel_path);
        let live_text = fs::read_to_string(&live_path).unwrap_or_else(|_| "<binary file>\n".into());
        let store_text = entry
            .files
            .get(&drift.rel_path)
            .and_then(|f| f.source_rel.as_deref())
            .and_then(|rel| fs::read_to_string(pkg_root.join(rel)).ok())
            .unwrap_or_else(|| "<store copy unavailable>\n".into());

        let diff = unified_diff(
            &format!("store/{id}/{}", drift.rel_path),
            &store_text,
            &format!("~/{}", drift.rel_path),
            &live_text,
        );
        diffs.push((drift.rel_path, diff));
    }
    diffs
}

pub fn home_relative_key(home: &Path, target: &Path) -> String {
    let canonical_home = fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    target
        .strip_prefix(&canonical_home)
        .or_else(|_| target.strip_prefix(home))
        .unwrap_or(target)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn roundtrips_lockfile_detects_drift_and_exports_bundle() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("home");
        fs::create_dir_all(home.join(".config/hypr")).unwrap();

        let paths = ZeroTsoaPaths::for_testing(&home);
        let pkg_file = paths
            .packages_dir()
            .join("alice/dots")
            .join("a".repeat(40))
            .join("hypr/hyprland.conf");
        fs::create_dir_all(pkg_file.parent().unwrap()).unwrap();
        fs::write(&pkg_file, b"gaps_in = 5\n").unwrap();

        let live_file = home.join(".config/hypr/hyprland.conf");
        fs::write(&live_file, b"gaps_in = 5\n").unwrap();
        let orig_hash = hash_file_blake3(&live_file).unwrap();

        let mut files = BTreeMap::new();
        files.insert(
            ".config/hypr/hyprland.conf".to_string(),
            LockedFile {
                blake3: orig_hash,
                mode: 0o644,
                kind: "file".to_string(),
                source_rel: Some("hypr/hyprland.conf".to_string()),
            },
        );

        let mut lock = Lockfile::default();
        lock.entries.insert(
            "alice/dots".to_string(),
            LockedEntry {
                repo: "https://github.com/alice/dots".to_string(),
                git_ref: "a".repeat(40),
                version: None,
                tier: 1,
                strategy: DeployStrategy::Copy,
                last_tx: "tx-1".to_string(),
                packages_added: vec![],
                files,
            },
        );
        lock.save(&paths).unwrap();

        let reloaded = Lockfile::load(&paths).unwrap();
        let clean = check_entry_drift(&paths, &reloaded.entries["alice/dots"]);
        assert_eq!(clean[0].state, DriftState::Clean);

        // User edits file locally -> Modified drift + unified diff
        fs::write(&live_file, b"gaps_in = 10\n").unwrap();
        let drifted = check_entry_drift(&paths, &reloaded.entries["alice/dots"]);
        assert_eq!(drifted[0].state, DriftState::Modified);

        let diffs = diff_entry_against_store(&paths, "alice/dots", &reloaded.entries["alice/dots"]);
        assert_eq!(diffs.len(), 1);
        assert!(diffs[0].1.contains("-gaps_in = 5"));
        assert!(diffs[0].1.contains("+gaps_in = 10"));

        let bundle_toml = reloaded.export_bundle().unwrap();
        let bundle = parse_bundle(&bundle_toml).unwrap();
        assert_eq!(bundle.entries.len(), 1);
        assert_eq!(bundle.entries[0].id, "alice/dots");
    }
}
