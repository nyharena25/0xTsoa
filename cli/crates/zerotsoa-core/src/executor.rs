use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use thiserror::Error;
use walkdir::WalkDir;

use crate::commands::InstallAction;
use crate::compat::HostProfile;
use crate::deploy::{
    DeployError, DeployStrategy, FileSnapshot, TransactionLog, TxOperation, TxStatus,
    atomic_write_bytes, hash_file_blake3, new_tx_id, resolve_safe_home_target, save_tx,
    store_blob_verified,
};
use crate::lockfile::{LockedFile, home_relative_key};
use crate::packages::{PackageMap, TranslatedPackage};
use crate::paths::ZeroTsoaPaths;
use crate::schema::ConfigData;

#[derive(Debug, Error)]
pub enum ExecError {
    #[error("step '{step}' failed (exit {code:?}): {command}")]
    CommandFailed {
        step: String,
        command: String,
        code: Option<i32>,
    },
    #[error("no supported package manager found on host ({distro}) for packages: {packages}")]
    NoPackageManager { distro: String, packages: String },
    #[error("deploy error: {0}")]
    Deploy(#[from] DeployError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone)]
pub struct ExecOptions {
    pub skip_packages: bool,
    pub force: bool,
    pub quiet: bool,
    /// When set, executes file mutations inside an isolated sandbox home directory
    /// and skips system/package-manager commands so the real `$HOME` and OS are untouched.
    pub sandbox_home: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct ExecReport {
    pub tx_id: String,
    pub steps_run: usize,
    pub packages_added: Vec<String>,
    pub deployed_files: BTreeMap<String, LockedFile>,
    pub notes: Vec<String>,
    pub sandbox_files: Vec<String>,
}

fn expand_home_token(raw: &str, home: &Path) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    let home_s = home.to_string_lossy();
    if trimmed == "~" || trimmed == "$HOME" {
        return home.to_path_buf();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home.join(rest);
    }
    if let Some(rest) = trimmed.strip_prefix("$HOME/") {
        return home.join(rest);
    }
    if trimmed.contains("$HOME") {
        return PathBuf::from(trimmed.replace("$HOME", &home_s));
    }
    PathBuf::from(trimmed)
}

fn to_tilde_if_in_home(path: &Path, home: &Path) -> Option<String> {
    let rel = path.strip_prefix(home).ok()?;
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    if rel_str.is_empty() {
        None
    } else {
        Some(format!("~/{rel_str}"))
    }
}

fn unquote_shell_string(raw: &str) -> String {
    let t = raw.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn build_package_install_cmd(
    host: &HostProfile,
    packages: &[String],
    aur: bool,
) -> Option<(String, Vec<String>)> {
    if packages.is_empty() {
        return None;
    }
    let has = |pm: &str| host.package_managers.iter().any(|p| p == pm);

    if aur {
        if has("paru") {
            let mut args = vec!["-S".into(), "--needed".into(), "--noconfirm".into()];
            args.extend(packages.iter().cloned());
            return Some(("paru".into(), args));
        }
        if has("yay") {
            let mut args = vec!["-S".into(), "--needed".into(), "--noconfirm".into()];
            args.extend(packages.iter().cloned());
            return Some(("yay".into(), args));
        }
        return None;
    }

    if has("pacman") {
        let mut args = vec![
            "pacman".into(),
            "-S".into(),
            "--needed".into(),
            "--noconfirm".into(),
        ];
        args.extend(packages.iter().cloned());
        return Some(("sudo".into(), args));
    }
    if has("apt-get") {
        let mut args = vec!["apt-get".into(), "install".into(), "-y".into()];
        args.extend(packages.iter().cloned());
        return Some(("sudo".into(), args));
    }
    if has("dnf") {
        let mut args = vec!["dnf".into(), "install".into(), "-y".into()];
        args.extend(packages.iter().cloned());
        return Some(("sudo".into(), args));
    }
    if has("zypper") {
        let mut args = vec![
            "zypper".into(),
            "--non-interactive".into(),
            "install".into(),
        ];
        args.extend(packages.iter().cloned());
        return Some(("sudo".into(), args));
    }
    if has("xbps-install") {
        let mut args = vec!["xbps-install".into(), "-Sy".into()];
        args.extend(packages.iter().cloned());
        return Some(("sudo".into(), args));
    }
    if has("apk") {
        let mut args = vec!["apk".into(), "add".into()];
        args.extend(packages.iter().cloned());
        return Some(("sudo".into(), args));
    }
    None
}

fn snapshot_path(
    store_dir: &Path,
    path: &Path,
) -> Result<BTreeMap<PathBuf, FileSnapshot>, DeployError> {
    let mut map = BTreeMap::new();
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(map);
    };
    if meta.file_type().is_symlink() {
        let target = fs::read_link(path)?;
        map.insert(path.to_path_buf(), FileSnapshot::Symlink { target });
    } else if meta.is_file() {
        let (blake3, mode) = store_blob_verified(store_dir, path)?;
        map.insert(path.to_path_buf(), FileSnapshot::File { blake3, mode });
    } else if meta.is_dir() {
        for entry in WalkDir::new(path).into_iter().filter_map(Result::ok) {
            let p = entry.path();
            if entry.file_type().is_symlink() {
                if let Ok(target) = fs::read_link(p) {
                    map.insert(p.to_path_buf(), FileSnapshot::Symlink { target });
                }
            } else if entry.file_type().is_file() {
                let (blake3, mode) = store_blob_verified(store_dir, p)?;
                map.insert(p.to_path_buf(), FileSnapshot::File { blake3, mode });
            }
        }
    }
    Ok(map)
}

fn run_bash(command: &str, cwd: &Path, target_home: &Path, quiet: bool) -> Result<(), ExecError> {
    let mut cmd = Command::new("bash");
    cmd.arg("-euo")
        .arg("pipefail")
        .arg("-c")
        .arg(command)
        .current_dir(cwd)
        .env("HOME", target_home);
    if quiet {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let status = cmd.status()?;
    if !status.success() {
        return Err(ExecError::CommandFailed {
            step: "exec".to_string(),
            command: command.to_string(),
            code: status.code(),
        });
    }
    Ok(())
}

/// Safely execute classified `install.steps` (Tier 1/2/3) with pre-execution BLAKE3
/// backups, WAL transaction logging, idempotent file appends, and optional `--sandbox-preview`.
pub fn execute_install_steps(
    paths: &ZeroTsoaPaths,
    entry_id: &str,
    cfg: &ConfigData,
    host: &HostProfile,
    pkg_map: Option<&PackageMap>,
    actions: &[(String, InstallAction)],
    opts: &ExecOptions,
) -> Result<ExecReport, ExecError> {
    let target_home = opts
        .sandbox_home
        .clone()
        .unwrap_or_else(|| paths.home.clone());
    fs::create_dir_all(&target_home)?;

    let is_sandbox = opts.sandbox_home.is_some();
    let work_dir = if let Some(sb) = &opts.sandbox_home {
        sb.join(".zerotsoa-work")
    } else {
        paths.packages_dir().join(entry_id).join(&cfg.source.git_ref)
    };
    fs::create_dir_all(&work_dir)?;

    let tx_id = new_tx_id();
    let mut tx = TransactionLog {
        version: 1,
        id: tx_id.clone(),
        entry: entry_id.to_string(),
        git_ref: cfg.source.git_ref.clone(),
        strategy: DeployStrategy::Copy,
        status: TxStatus::Preparing,
        operations: Vec::new(),
    };
    if !is_sandbox {
        save_tx(paths, &tx)?;
    }

    // Collect candidate home paths that will be modified so we can back them up before running.
    let mut watched_targets: BTreeSet<PathBuf> = BTreeSet::new();
    let mut before_snaps: BTreeMap<PathBuf, FileSnapshot> = BTreeMap::new();
    let store_dir = paths.store_dir();

    for (_, action) in actions {
        let candidate = match action {
            InstallAction::Copy { dest, .. } => Some(expand_home_token(dest, &target_home)),
            InstallAction::Append { file, .. } => Some(expand_home_token(file, &target_home)),
            InstallAction::Clone { dest: Some(d), .. } => Some(expand_home_token(d, &target_home)),
            _ => None,
        };
        if let Some(p) = candidate {
            if let Some(tilde) = to_tilde_if_in_home(&p, &target_home) {
                let safe = resolve_safe_home_target(&target_home, &tilde)?;
                watched_targets.insert(safe.clone());
                if !is_sandbox {
                    for (k, v) in snapshot_path(&store_dir, &safe)? {
                        before_snaps.entry(k).or_insert(v);
                    }
                }
            }
        }
    }

    tx.status = TxStatus::Applying;
    if !is_sandbox {
        save_tx(paths, &tx)?;
    }

    let mut cwd = work_dir;
    let mut steps_run = 0usize;
    let mut packages_added = Vec::new();
    let mut notes = Vec::new();

    for (step_id, action) in actions {
        match action {
            InstallAction::Note { text } => {
                if !opts.quiet {
                    println!("  [{step_id}] [note] {text}");
                }
                notes.push(text.clone());
            }
            InstallAction::Package { packages, aur } => {
                if opts.skip_packages || is_sandbox {
                    if !opts.quiet {
                        println!(
                            "  [{step_id}] [skipped] packages ({})",
                            if is_sandbox { "sandbox preview" } else { "--skip-packages" }
                        );
                    }
                    continue;
                }
                if *aur && !host.is_arch_family() {
                    if !opts.quiet {
                        eprintln!(
                            "  [{step_id}] [warn] skipping AUR packages on {}: {}",
                            host.distro_id,
                            packages.join(", ")
                        );
                    }
                    continue;
                }
                let mut resolved = Vec::new();
                for p in packages {
                    if let Some(map) = pkg_map {
                        match map.translate(p, &host.distro_id) {
                            TranslatedPackage::Mapped(list) => resolved.extend(list),
                            TranslatedPackage::Unavailable => {
                                if !opts.quiet {
                                    eprintln!(
                                        "  [{step_id}] [warn] package '{p}' is unavailable in official {} repos",
                                        host.distro_id
                                    );
                                }
                            }
                            TranslatedPackage::Unmapped(raw) => resolved.push(raw),
                        }
                    } else {
                        resolved.push(p.clone());
                    }
                }
                if resolved.is_empty() {
                    continue;
                }
                let Some((prog, args)) = build_package_install_cmd(host, &resolved, *aur) else {
                    return Err(ExecError::NoPackageManager {
                        distro: host.distro_id.clone(),
                        packages: resolved.join(", "),
                    });
                };
                if !opts.quiet {
                    println!("  [{step_id}] [package] {prog} {}", args.join(" "));
                }
                let status = Command::new(&prog).args(&args).status()?;
                if !status.success() {
                    tx.status = TxStatus::Failed;
                    let _ = save_tx(paths, &tx);
                    return Err(ExecError::CommandFailed {
                        step: step_id.clone(),
                        command: format!("{prog} {}", args.join(" ")),
                        code: status.code(),
                    });
                }
                packages_added.extend(resolved);
                steps_run += 1;
            }
            InstallAction::Clone { args, dest } => {
                if let Some(d) = dest {
                    let expanded = expand_home_token(d, &target_home);
                    if expanded.exists() {
                        if opts.force {
                            if expanded.is_dir() {
                                fs::remove_dir_all(&expanded)?;
                            } else {
                                fs::remove_file(&expanded)?;
                            }
                        } else {
                            if !opts.quiet {
                                println!(
                                    "  [{step_id}] [clone] destination '{}' already exists (use --force to replace)",
                                    expanded.display()
                                );
                            }
                            continue;
                        }
                    }
                    if let Some(parent) = expanded.parent() {
                        fs::create_dir_all(parent)?;
                    }
                }
                let cmd_str = format!("git clone {args}");
                if !opts.quiet {
                    println!("  [{step_id}] [clone] {cmd_str}");
                }
                run_bash(&cmd_str, &cwd, &target_home, opts.quiet).inspect_err(|_| {
                    tx.status = TxStatus::Failed;
                    if !is_sandbox {
                        let _ = save_tx(paths, &tx);
                    }
                })?;
                steps_run += 1;
            }
            InstallAction::Copy { args, dest } => {
                let expanded_dest = expand_home_token(dest, &target_home);
                if let Some(tilde) = to_tilde_if_in_home(&expanded_dest, &target_home) {
                    let _ = resolve_safe_home_target(&target_home, &tilde)?;
                }
                if dest.ends_with('/') {
                    fs::create_dir_all(&expanded_dest)?;
                } else if let Some(parent) = expanded_dest.parent() {
                    fs::create_dir_all(parent)?;
                }
                let cmd_str = format!("cp {args}");
                if !opts.quiet {
                    println!("  [{step_id}] [copy] {cmd_str}");
                }
                run_bash(&cmd_str, &cwd, &target_home, opts.quiet).inspect_err(|_| {
                    tx.status = TxStatus::Failed;
                    if !is_sandbox {
                        let _ = save_tx(paths, &tx);
                    }
                })?;
                steps_run += 1;
            }
            InstallAction::Append { line, file } => {
                let expanded = expand_home_token(file, &target_home);
                let safe_path = if let Some(tilde) = to_tilde_if_in_home(&expanded, &target_home) {
                    resolve_safe_home_target(&target_home, &tilde)?
                } else {
                    expanded
                };
                let text_line = unquote_shell_string(line);
                let existing = fs::read_to_string(&safe_path).unwrap_or_default();
                let already_present = existing.lines().any(|l| l.trim() == text_line.trim());
                if already_present {
                    if !opts.quiet {
                        println!(
                            "  [{step_id}] [append] already present in {}",
                            safe_path.display()
                        );
                    }
                } else {
                    let mut updated = existing;
                    if !updated.is_empty() && !updated.ends_with('\n') {
                        updated.push('\n');
                    }
                    updated.push_str(&text_line);
                    updated.push('\n');
                    atomic_write_bytes(&safe_path, updated.as_bytes(), 0o644)?;
                    if !opts.quiet {
                        println!("  [{step_id}] [append] {} += {text_line}", safe_path.display());
                    }
                }
                watched_targets.insert(safe_path);
                steps_run += 1;
            }
            InstallAction::Reload { command } => {
                if is_sandbox {
                    if !opts.quiet {
                        println!("  [{step_id}] [sandbox] skipped reload: {command}");
                    }
                    continue;
                }
                if !opts.quiet {
                    println!("  [{step_id}] [reload] {command}");
                }
                if let Err(e) = run_bash(command, &cwd, &target_home, opts.quiet) {
                    if !opts.quiet {
                        eprintln!("  [{step_id}] [warn] reload command did not succeed (non-fatal): {e}");
                    }
                }
                steps_run += 1;
            }
            InstallAction::System { command } => {
                if is_sandbox {
                    if !opts.quiet {
                        println!("  [{step_id}] [sandbox] skipped system command: {command}");
                    }
                    continue;
                }
                if !opts.quiet {
                    println!("  [{step_id}] [system] {command}");
                }
                run_bash(command, &cwd, &target_home, opts.quiet).inspect_err(|_| {
                    tx.status = TxStatus::Failed;
                    let _ = save_tx(paths, &tx);
                })?;
                steps_run += 1;
            }
            InstallAction::Upstream { command } | InstallAction::Exec { command } => {
                // Handle standalone `cd <dir>` so subsequent steps run in that directory.
                if let Some(dir_arg) = command.trim().strip_prefix("cd ") {
                    let trimmed = dir_arg.trim();
                    if !trimmed.contains("&&") && !trimmed.contains(';') {
                        let next = expand_home_token(trimmed, &target_home);
                        let resolved = if next.is_absolute() {
                            next
                        } else {
                            cwd.join(next)
                        };
                        if resolved.is_dir() {
                            cwd = resolved;
                            steps_run += 1;
                            continue;
                        }
                    }
                }
                if !opts.quiet {
                    println!("  [{step_id}] [run] {command}");
                }
                run_bash(command, &cwd, &target_home, opts.quiet).inspect_err(|_| {
                    tx.status = TxStatus::Failed;
                    if !is_sandbox {
                        let _ = save_tx(paths, &tx);
                    }
                })?;
                steps_run += 1;
            }
        }
    }

    // Record all touched/created files inside target_home into TransactionLog and Lockfile.
    let mut deployed_files = BTreeMap::new();
    let mut recorded_paths: BTreeSet<PathBuf> = BTreeSet::new();
    let mut sandbox_files = Vec::new();

    if is_sandbox {
        for entry in WalkDir::new(&target_home)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
        {
            if let Ok(rel) = entry.path().strip_prefix(&target_home) {
                let s = rel.to_string_lossy().replace('\\', "/");
                if !s.starts_with(".zerotsoa-work/") {
                    sandbox_files.push(format!("~/{s}"));
                }
            }
        }
        sandbox_files.sort();
    } else {
        for target in &watched_targets {
            if target.is_file() {
                recorded_paths.insert(target.clone());
            } else if target.is_dir() {
                for entry in WalkDir::new(target)
                    .into_iter()
                    .filter_map(Result::ok)
                    .filter(|e| e.file_type().is_file())
                {
                    recorded_paths.insert(entry.into_path());
                }
            }
        }

        for p in recorded_paths {
            let Ok(hash) = hash_file_blake3(&p) else {
                continue;
            };
            let mode = fs::metadata(&p).map_or(0o644, |m| {
                use std::os::unix::fs::PermissionsExt;
                m.permissions().mode() & 0o777
            });
            let before = before_snaps.get(&p).cloned();
            tx.operations.push(TxOperation {
                path: p.clone(),
                before,
                after: FileSnapshot::File {
                    blake3: hash.clone(),
                    mode,
                },
                applied: true,
            });
            let rel_key = home_relative_key(&target_home, &p);
            deployed_files.insert(
                rel_key,
                LockedFile {
                    blake3: hash,
                    mode,
                    kind: "file".to_string(),
                    source_rel: None,
                },
            );
        }

        tx.status = TxStatus::Committed;
        save_tx(paths, &tx)?;
    }

    Ok(ExecReport {
        tx_id,
        steps_run,
        packages_added,
        deployed_files,
        notes,
        sandbox_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deploy::rollback_transaction;

    fn sample_cfg() -> ConfigData {
        serde_json::from_value(serde_json::json!({
            "name": "Test Steps",
            "author": { "name": "alice", "github": "alice" },
            "summary": "Test legacy install.steps execution",
            "license": "MIT",
            "category": "tool",
            "wm": "any",
            "distros": ["any"],
            "themeStyle": "minimalist",
            "displayServer": "any",
            "tags": [],
            "source": {
                "repo": "https://github.com/alice/test-steps",
                "ref": "a".repeat(40),
                "readme": "README.md"
            },
            "updatedAt": "2026-12-08",
            "screenshots": []
        }))
        .unwrap()
    }

    #[test]
    fn executes_copy_and_idempotent_append_with_clean_rollback() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        fs::create_dir_all(home.join(".config/demo")).unwrap();
        let rc = home.join(".bashrc");
        fs::write(&rc, "# existing\n").unwrap();
        let existing_cfg = home.join(".config/demo/app.conf");
        fs::write(&existing_cfg, "old=1\n").unwrap();

        let paths = ZeroTsoaPaths::for_testing(&home);
        let cfg = sample_cfg();
        let host = HostProfile::simulated("ubuntu", "wayland");

        // Prepare source file inside work_dir
        let work_dir = paths
            .packages_dir()
            .join("alice/test-steps")
            .join(&cfg.source.git_ref);
        fs::create_dir_all(&work_dir).unwrap();
        fs::write(work_dir.join("app.conf"), "new=2\n").unwrap();

        let actions = vec![
            (
                "copy".to_string(),
                InstallAction::Copy {
                    args: "app.conf ~/.config/demo/app.conf".to_string(),
                    dest: "~/.config/demo/app.conf".to_string(),
                },
            ),
            (
                "append".to_string(),
                InstallAction::Append {
                    line: "\"export DEMO=1\"".to_string(),
                    file: "~/.bashrc".to_string(),
                },
            ),
            (
                "append2".to_string(),
                InstallAction::Append {
                    line: "\"export DEMO=1\"".to_string(),
                    file: "~/.bashrc".to_string(),
                },
            ),
            (
                "note".to_string(),
                InstallAction::Note {
                    text: "Restart shell".to_string(),
                },
            ),
        ];

        let report = execute_install_steps(
            &paths,
            "alice/test-steps",
            &cfg,
            &host,
            None,
            &actions,
            &ExecOptions {
                skip_packages: true,
                force: false,
                quiet: true,
                sandbox_home: None,
            },
        )
        .unwrap();

        assert_eq!(fs::read_to_string(&existing_cfg).unwrap(), "new=2\n");
        let rc_after = fs::read_to_string(&rc).unwrap();
        assert_eq!(rc_after.matches("export DEMO=1").count(), 1);
        assert_eq!(report.notes, vec!["Restart shell"]);
        assert!(report.deployed_files.contains_key(".config/demo/app.conf"));
        assert!(report.deployed_files.contains_key(".bashrc"));

        // Rollback must restore BOTH files to their exact pre-install contents!
        let restored = rollback_transaction(&paths, &report.tx_id).unwrap();
        assert_eq!(restored, 2);
        assert_eq!(fs::read_to_string(&existing_cfg).unwrap(), "old=1\n");
        assert_eq!(fs::read_to_string(&rc).unwrap(), "# existing\n");
    }

    #[test]
    fn sandbox_preview_leaves_real_home_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let real_home = tmp.path().join("real-home");
        let sandbox = tmp.path().join("sandbox-home");
        fs::create_dir_all(&real_home).unwrap();

        let paths = ZeroTsoaPaths::for_testing(&real_home);
        let cfg = sample_cfg();
        let host = HostProfile::simulated("ubuntu", "wayland");

        let actions = vec![
            (
                "sys".to_string(),
                InstallAction::System {
                    command: "sudo false".to_string(),
                },
            ),
            (
                "append".to_string(),
                InstallAction::Append {
                    line: "'export PREVIEW=1'".to_string(),
                    file: "~/.zshrc".to_string(),
                },
            ),
        ];

        let report = execute_install_steps(
            &paths,
            "alice/test-steps",
            &cfg,
            &host,
            None,
            &actions,
            &ExecOptions {
                skip_packages: false,
                force: false,
                quiet: true,
                sandbox_home: Some(sandbox.clone()),
            },
        )
        .unwrap();

        assert!(!real_home.join(".zshrc").exists());
        assert!(sandbox.join(".zshrc").is_file());
        assert_eq!(report.sandbox_files, vec!["~/.zshrc"]);
    }
}
