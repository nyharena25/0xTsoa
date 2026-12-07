use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use walkdir::WalkDir;

use crate::lockfile::{LockedFile, home_relative_key, unified_diff};
use crate::paths::ZeroTsoaPaths;
use crate::schema::{DeployMapping, is_protected_home_path};

#[derive(Debug, Error)]
pub enum DeployError {
    #[error("path '{0}' escapes $HOME or contains traversal segments")]
    PathEscape(String),
    #[error("refusing to write to protected path '{0}'")]
    ProtectedPath(String),
    #[error("source path not found: {0}")]
    MissingSource(PathBuf),
    #[error("backup verification failed for '{0}' (BLAKE3 mismatch)")]
    BackupVerificationFailed(PathBuf),
    #[error("transaction not found: {0}")]
    TransactionNotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeployStrategy {
    Copy,
    Symlink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxStatus {
    Preparing,
    Applying,
    Committed,
    Failed,
    RolledBack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum FileSnapshot {
    File { blake3: String, mode: u32 },
    Symlink { target: PathBuf },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxOperation {
    pub path: PathBuf,
    pub before: Option<FileSnapshot>,
    pub after: FileSnapshot,
    pub applied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransactionLog {
    pub version: u32,
    pub id: String,
    pub entry: String,
    pub git_ref: String,
    pub strategy: DeployStrategy,
    pub status: TxStatus,
    pub operations: Vec<TxOperation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    Keep,
    Replace,
}

#[derive(Debug, Clone)]
pub struct FileMapping {
    pub source: PathBuf,
    pub source_rel: Option<String>,
    pub target_tilde: String,
    pub executable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum PlannedFileState {
    New,
    Identical,
    Conflict { diff: Option<String> },
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedFileOp {
    pub target_tilde: String,
    pub target_path: PathBuf,
    pub state: PlannedFileState,
}

#[derive(Debug, Clone)]
pub struct DeployReport {
    pub tx_id: String,
    pub applied: usize,
    pub identical: usize,
    pub kept_conflicts: Vec<PathBuf>,
    pub deployed_files: BTreeMap<String, LockedFile>,
}

/// Expand Schema v1.1 `DeployMapping` items (files or directories) under `pkg_root`
/// into deterministic, sorted per-file `FileMapping` operations.
pub fn expand_deploy_mappings(
    pkg_root: &Path,
    mappings: &[DeployMapping],
) -> Result<Vec<FileMapping>, DeployError> {
    let mut out = Vec::new();
    for m in mappings {
        let src = pkg_root.join(&m.from);
        if !src.exists() {
            return Err(DeployError::MissingSource(src));
        }
        if src.is_file() {
            out.push(FileMapping {
                source: src,
                source_rel: Some(m.from.clone()),
                target_tilde: m.to.clone(),
                executable: m.executable,
            });
        } else if src.is_dir() {
            let mut entries: Vec<PathBuf> = WalkDir::new(&src)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_file())
                .map(|e| e.into_path())
                .collect();
            entries.sort();

            let dest_base = m.to.trim_end_matches('/');
            for file in entries {
                let rel_in_dir = file
                    .strip_prefix(&src)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/");
                let rel_in_pkg = file
                    .strip_prefix(pkg_root)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(FileMapping {
                    source: file,
                    source_rel: Some(rel_in_pkg),
                    target_tilde: format!("{dest_base}/{rel_in_dir}"),
                    executable: m.executable,
                });
            }
        }
    }
    Ok(out)
}

/// Pure read-only dry-run planner: computes New / Identical / Conflict + unified diff
/// without touching `$HOME` or state files.
pub fn plan_mappings(
    paths: &ZeroTsoaPaths,
    mappings: &[FileMapping],
    strategy: DeployStrategy,
) -> Result<Vec<PlannedFileOp>, DeployError> {
    let mut plan = Vec::new();
    for m in mappings {
        if !m.source.exists() {
            return Err(DeployError::MissingSource(m.source.clone()));
        }
        let target = resolve_safe_home_target(&paths.home, &m.target_tilde)?;
        let state = match fs::symlink_metadata(&target) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let existing = fs::read_link(&target)?;
                if strategy == DeployStrategy::Symlink && existing == m.source {
                    PlannedFileState::Identical
                } else {
                    PlannedFileState::Conflict { diff: None }
                }
            }
            Ok(_) => {
                let existing_hash = hash_file_blake3(&target)?;
                let src_hash = hash_file_blake3(&m.source)?;
                if strategy == DeployStrategy::Copy && existing_hash == src_hash {
                    PlannedFileState::Identical
                } else {
                    let diff = match (fs::read_to_string(&target), fs::read_to_string(&m.source)) {
                        (Ok(old), Ok(new)) => Some(unified_diff(
                            &m.target_tilde,
                            &old,
                            &format!("incoming/{}", m.source_rel.as_deref().unwrap_or("file")),
                            &new,
                        )),
                        _ => None,
                    };
                    PlannedFileState::Conflict { diff }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => PlannedFileState::New,
            Err(e) => return Err(DeployError::Io(e)),
        };
        plan.push(PlannedFileOp {
            target_tilde: m.target_tilde.clone(),
            target_path: target,
            state,
        });
    }
    Ok(plan)
}

/// Canonical `$HOME` path jail: resolves the deepest existing ancestor via `fs::canonicalize`
/// without dereferencing the leaf, rejecting intermediate symlink escapes outside `$HOME`
/// and protected paths (`~/.ssh`, `~/.gnupg`, etc.).
pub fn resolve_safe_home_target(home: &Path, target_tilde: &str) -> Result<PathBuf, DeployError> {
    if is_protected_home_path(target_tilde) {
        return Err(DeployError::ProtectedPath(target_tilde.to_string()));
    }
    let Some(rel_str) = target_tilde.strip_prefix("~/") else {
        return Err(DeployError::PathEscape(target_tilde.to_string()));
    };
    if rel_str.is_empty() {
        return Err(DeployError::PathEscape(target_tilde.to_string()));
    }

    let rel = Path::new(rel_str);
    for comp in rel.components() {
        match comp {
            Component::Normal(_) => {}
            _ => return Err(DeployError::PathEscape(target_tilde.to_string())),
        }
    }

    let canonical_home = fs::canonicalize(home)?;
    let full = canonical_home.join(rel);

    // Walk up from parent to find the deepest existing ancestor and verify it stays inside $HOME.
    let mut probe = full.parent().unwrap_or(&canonical_home).to_path_buf();
    let mut missing_tail = Vec::new();
    while !probe.exists() {
        let Some(name) = probe.file_name() else {
            return Err(DeployError::PathEscape(target_tilde.to_string()));
        };
        missing_tail.push(name.to_os_string());
        let Some(parent) = probe.parent() else {
            return Err(DeployError::PathEscape(target_tilde.to_string()));
        };
        probe = parent.to_path_buf();
    }

    let canonical_ancestor = fs::canonicalize(&probe)?;
    if !canonical_ancestor.starts_with(&canonical_home) {
        return Err(DeployError::PathEscape(target_tilde.to_string()));
    }

    let mut resolved = canonical_ancestor;
    for seg in missing_tail.into_iter().rev() {
        resolved.push(seg);
    }
    if let Some(leaf) = full.file_name() {
        resolved.push(leaf);
    }
    if resolved == canonical_home || !resolved.starts_with(&canonical_home) {
        return Err(DeployError::PathEscape(target_tilde.to_string()));
    }
    Ok(resolved)
}

pub fn hash_file_blake3(path: &Path) -> Result<String, DeployError> {
    let bytes = fs::read(path)?;
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

pub(crate) fn store_blob_verified(store_dir: &Path, src: &Path) -> Result<(String, u32), DeployError> {
    fs::create_dir_all(store_dir)?;
    let bytes = fs::read(src)?;
    let expected = blake3::hash(&bytes).to_hex().to_string();
    let mode = fs::metadata(src)?.permissions().mode() & 0o777;
    let blob_path = store_dir.join(&expected);

    if !blob_path.exists() {
        atomic_write_bytes(&blob_path, &bytes, 0o600)?;
    }

    // Re-read and verify stored blob integrity before mutating live files.
    let verified = hash_file_blake3(&blob_path)?;
    if verified != expected {
        return Err(DeployError::BackupVerificationFailed(src.to_path_buf()));
    }
    Ok((expected, mode))
}

fn temp_sibling(target: &Path) -> PathBuf {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let pid = std::process::id();
    parent.join(format!(".zerotsoa.tmp.{pid}.{nanos}"))
}

/// Atomic file write in the same directory as `target` (`write` -> `chmod` -> `sync_all` -> `rename`).
pub fn atomic_write_bytes(target: &Path, bytes: &[u8], mode: u32) -> Result<(), DeployError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = temp_sibling(target);
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.set_permissions(fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
    }
    fs::rename(&tmp, target)?;
    Ok(())
}

/// Atomic symlink creation via sibling temp symlink + `rename(2)`.
pub fn atomic_symlink(link_target: &Path, dest: &Path) -> Result<(), DeployError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = temp_sibling(dest);
    symlink(link_target, &tmp)?;
    fs::rename(&tmp, dest)?;
    Ok(())
}

pub(crate) fn save_tx(paths: &ZeroTsoaPaths, tx: &TransactionLog) -> Result<(), DeployError> {
    let tx_file = paths.tx_dir().join(format!("{}.json", tx.id));
    let body = serde_json::to_vec_pretty(tx)?;
    atomic_write_bytes(&tx_file, &body, 0o600)
}

pub(crate) fn new_tx_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("tx-{nanos}")
}

/// Transactionally deploy file mappings into `$HOME` using CAS snapshots, WAL, and atomic rename.
pub fn deploy_mappings(
    paths: &ZeroTsoaPaths,
    entry: &str,
    git_ref: &str,
    mappings: &[FileMapping],
    strategy: DeployStrategy,
    conflict_policy: ConflictPolicy,
) -> Result<DeployReport, DeployError> {
    let mut tx = TransactionLog {
        version: 1,
        id: new_tx_id(),
        entry: entry.to_string(),
        git_ref: git_ref.to_string(),
        strategy,
        status: TxStatus::Preparing,
        operations: Vec::new(),
    };
    save_tx(paths, &tx)?;

    let mut identical = 0usize;
    let mut kept_conflicts = Vec::new();
    let mut deployed_files = BTreeMap::new();
    let mut planned: Vec<(FileMapping, PathBuf, Option<FileSnapshot>, FileSnapshot)> = Vec::new();

    for m in mappings {
        if !m.source.exists() {
            return Err(DeployError::MissingSource(m.source.clone()));
        }
        let target = resolve_safe_home_target(&paths.home, &m.target_tilde)?;
        let src_hash = hash_file_blake3(&m.source)?;
        let src_mode = if m.executable {
            0o755
        } else {
            fs::metadata(&m.source)?.permissions().mode() & 0o777
        };

        let before = match fs::symlink_metadata(&target) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let existing_link = fs::read_link(&target)?;
                if strategy == DeployStrategy::Symlink && existing_link == m.source {
                    identical += 1;
                    deployed_files.insert(
                        home_relative_key(&paths.home, &target),
                        LockedFile {
                            blake3: src_hash,
                            mode: src_mode,
                            kind: "symlink".to_string(),
                            source_rel: m.source_rel.clone(),
                        },
                    );
                    continue;
                }
                if conflict_policy == ConflictPolicy::Keep {
                    kept_conflicts.push(target);
                    continue;
                }
                Some(FileSnapshot::Symlink {
                    target: existing_link,
                })
            }
            Ok(_) => {
                let existing_hash = hash_file_blake3(&target)?;
                if strategy == DeployStrategy::Copy && existing_hash == src_hash {
                    identical += 1;
                    deployed_files.insert(
                        home_relative_key(&paths.home, &target),
                        LockedFile {
                            blake3: src_hash,
                            mode: src_mode,
                            kind: "file".to_string(),
                            source_rel: m.source_rel.clone(),
                        },
                    );
                    continue;
                }
                if conflict_policy == ConflictPolicy::Keep {
                    kept_conflicts.push(target);
                    continue;
                }
                let (blake3, mode) = store_blob_verified(&paths.store_dir(), &target)?;
                Some(FileSnapshot::File { blake3, mode })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(DeployError::Io(e)),
        };

        let after = match strategy {
            DeployStrategy::Copy => FileSnapshot::File {
                blake3: src_hash.clone(),
                mode: src_mode,
            },
            DeployStrategy::Symlink => FileSnapshot::Symlink {
                target: m.source.clone(),
            },
        };

        deployed_files.insert(
            home_relative_key(&paths.home, &target),
            LockedFile {
                blake3: src_hash,
                mode: src_mode,
                kind: match strategy {
                    DeployStrategy::Copy => "file".to_string(),
                    DeployStrategy::Symlink => "symlink".to_string(),
                },
                source_rel: m.source_rel.clone(),
            },
        );

        tx.operations.push(TxOperation {
            path: target.clone(),
            before: before.clone(),
            after: after.clone(),
            applied: false,
        });
        planned.push((m.clone(), target, before, after));
    }

    tx.status = TxStatus::Applying;
    save_tx(paths, &tx)?;

    for (idx, (m, target, _, after)) in planned.iter().enumerate() {
        match after {
            FileSnapshot::File { mode, .. } => {
                let bytes = fs::read(&m.source)?;
                atomic_write_bytes(target, &bytes, *mode)?;
            }
            FileSnapshot::Symlink { target: link_src } => {
                atomic_symlink(link_src, target)?;
            }
        }
        tx.operations[idx].applied = true;
        save_tx(paths, &tx)?;
    }

    tx.status = TxStatus::Committed;
    save_tx(paths, &tx)?;

    Ok(DeployReport {
        tx_id: tx.id,
        applied: planned.len(),
        identical,
        kept_conflicts,
        deployed_files,
    })
}

/// List any transactions left in `Preparing` or `Applying` status after an interrupted run.
pub fn find_incomplete_transactions(paths: &ZeroTsoaPaths) -> Result<Vec<TransactionLog>, DeployError> {
    let mut incomplete = Vec::new();
    let tx_dir = paths.tx_dir();
    if !tx_dir.is_dir() {
        return Ok(incomplete);
    }
    for entry in fs::read_dir(tx_dir)? {
        let p = entry?.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(tx) = serde_json::from_slice::<TransactionLog>(&fs::read(&p)?) {
            if matches!(tx.status, TxStatus::Preparing | TxStatus::Applying) {
                incomplete.push(tx);
            }
        }
    }
    incomplete.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(incomplete)
}

/// Reversible rollback: archives current files to `undone/<tx-id>/` and restores CAS snapshots.
pub fn rollback_transaction(paths: &ZeroTsoaPaths, tx_id: &str) -> Result<usize, DeployError> {
    let tx_file = paths.tx_dir().join(format!("{tx_id}.json"));
    if !tx_file.exists() {
        return Err(DeployError::TransactionNotFound(tx_id.to_string()));
    }
    let mut tx: TransactionLog = serde_json::from_slice(&fs::read(&tx_file)?)?;
    let undone_dir = paths.undone_dir().join(tx_id);
    fs::create_dir_all(&undone_dir)?;

    let mut restored = 0usize;
    let mut undone_manifest = BTreeMap::new();

    for (i, op) in tx.operations.iter().enumerate().rev() {
        if !op.applied {
            continue;
        }
        // Move current state aside into undone/<tx-id>/ so rollback itself can be undone.
        if fs::symlink_metadata(&op.path).is_ok() {
            let aside = undone_dir.join(format!("item-{i}"));
            fs::rename(&op.path, &aside)?;
            undone_manifest.insert(op.path.to_string_lossy().to_string(), format!("item-{i}"));
        }

        if let Some(before) = &op.before {
            match before {
                FileSnapshot::File { blake3, mode } => {
                    let blob = paths.store_dir().join(blake3);
                    let bytes = fs::read(&blob)?;
                    atomic_write_bytes(&op.path, &bytes, *mode)?;
                }
                FileSnapshot::Symlink { target } => {
                    atomic_symlink(target, &op.path)?;
                }
            }
        }
        restored += 1;
    }

    let manifest_bytes = serde_json::to_vec_pretty(&undone_manifest)?;
    atomic_write_bytes(&undone_dir.join("manifest.json"), &manifest_bytes, 0o600)?;

    tx.status = TxStatus::RolledBack;
    save_tx(paths, &tx)?;
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn copy_deploy_conflict_and_reversible_rollback() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("home");
        let pkg = tmp.path().join("pkg");
        fs::create_dir_all(home.join(".config/hypr")).unwrap();
        fs::create_dir_all(&pkg).unwrap();

        let existing = home.join(".config/hypr/hyprland.conf");
        fs::write(&existing, b"original-user-config\n").unwrap();

        let incoming_existing = pkg.join("hyprland.conf");
        let incoming_new = pkg.join("waybar.json");
        fs::write(&incoming_existing, b"new-upstream-config\n").unwrap();
        fs::write(&incoming_new, b"{\"layer\":\"top\"}\n").unwrap();

        let paths = ZeroTsoaPaths::for_testing(&home);
        let mappings = vec![
            FileMapping {
                source: incoming_existing.clone(),
                source_rel: Some("hyprland.conf".to_string()),
                target_tilde: "~/.config/hypr/hyprland.conf".to_string(),
                executable: false,
            },
            FileMapping {
                source: incoming_new.clone(),
                source_rel: Some("waybar.json".to_string()),
                target_tilde: "~/.config/waybar/config.json".to_string(),
                executable: false,
            },
        ];

        // 1. Keep policy preserves conflicting file while installing new file
        let keep_report = deploy_mappings(
            &paths,
            "alice/dots",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            &mappings,
            DeployStrategy::Copy,
            ConflictPolicy::Keep,
        )
        .unwrap();
        assert_eq!(keep_report.applied, 1);
        assert_eq!(keep_report.kept_conflicts.len(), 1);
        assert_eq!(fs::read_to_string(&existing).unwrap(), "original-user-config\n");
        assert!(home.join(".config/waybar/config.json").exists());

        // 2. Replace policy backs up into CAS and atomically replaces
        let replace_report = deploy_mappings(
            &paths,
            "alice/dots",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            &mappings,
            DeployStrategy::Copy,
            ConflictPolicy::Replace,
        )
        .unwrap();
        assert_eq!(replace_report.applied, 1);
        assert_eq!(replace_report.identical, 1);
        assert_eq!(fs::read_to_string(&existing).unwrap(), "new-upstream-config\n");

        // 3. Rollback restores original file and preserves pre-rollback version in undone/
        let count = rollback_transaction(&paths, &replace_report.tx_id).unwrap();
        assert_eq!(count, 1);
        assert_eq!(fs::read_to_string(&existing).unwrap(), "original-user-config\n");
        assert!(paths.undone_dir().join(&replace_report.tx_id).join("manifest.json").exists());
    }

    #[test]
    fn symlink_mode_and_path_jail_protections() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("home");
        let outside = tmp.path().join("outside");
        let pkg = tmp.path().join("pkg");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&pkg).unwrap();

        // Intermediate symlink pointing outside $HOME must be blocked by canonical path jail!
        symlink(&outside, home.join("escape")).unwrap();
        let err = resolve_safe_home_target(&home, "~/escape/pwned.conf").unwrap_err();
        assert!(matches!(err, DeployError::PathEscape(_)));

        // Protected ~/.ssh must be blocked!
        let ssh_err = resolve_safe_home_target(&home, "~/.ssh/authorized_keys").unwrap_err();
        assert!(matches!(ssh_err, DeployError::ProtectedPath(_)));

        // Valid symlink deploy succeeds
        let src = pkg.join("init.lua");
        fs::write(&src, b"-- nvim\n").unwrap();
        let paths = ZeroTsoaPaths::for_testing(&home);
        let report = deploy_mappings(
            &paths,
            "alice/nvim",
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            &[FileMapping {
                source: src.clone(),
                source_rel: Some("init.lua".to_string()),
                target_tilde: "~/.config/nvim/init.lua".to_string(),
                executable: false,
            }],
            DeployStrategy::Symlink,
            ConflictPolicy::Replace,
        )
        .unwrap();
        assert_eq!(report.applied, 1);
        assert_eq!(fs::read_link(home.join(".config/nvim/init.lua")).unwrap(), src);
    }
}
