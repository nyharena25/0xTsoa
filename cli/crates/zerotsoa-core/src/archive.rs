use std::fs;
use std::io::{Cursor, Read};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;
use tar::{Archive, EntryType};
use thiserror::Error;

use crate::paths::ZeroTsoaPaths;
use crate::schema::{Source, is_pinned_ref, normalize_repo_url};

const MAX_TARBALL_BYTES: u64 = 100 * 1024 * 1024;
const USER_AGENT: &str = concat!("zerotsoa/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("ref '{0}' is not pinned (must be a 40-char SHA or version tag)")]
    UnpinnedRef(String),
    #[error("unsupported or invalid source repository URL: '{0}'")]
    UnsupportedRepo(String),
    #[error("archive entry '{0}' escapes extraction root (zip-slip blocked)")]
    PathTraversal(String),
    #[error("archive entry '{0}' uses disallowed file type")]
    DisallowedEntryType(String),
    #[error("symlink '{path}' target '{target}' escapes extraction root")]
    SymlinkEscape { path: String, target: String },
    #[error("offline or connection lost while downloading '{url}': {message}\n  Hint: check your internet connection and retry. Already-downloaded setups and local rollback/uninstall remain available.")]
    Download { url: String, message: String },
    #[error("connection interrupted during download of '{url}': {message}\n  Hint: partial data was discarded safely; reconnect and rerun `zerotsoa install`.")]
    DownloadInterrupted { url: String, message: String },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Build the deterministic pinned `.tar.gz` URL for GitHub, GitLab, or Codeberg.
pub fn pinned_tarball_url(repo: &str, git_ref: &str) -> Result<String, ArchiveError> {
    if !is_pinned_ref(git_ref) {
        return Err(ArchiveError::UnpinnedRef(git_ref.to_string()));
    }
    let cleaned = repo
        .trim()
        .trim_end_matches('/')
        .strip_suffix(".git")
        .unwrap_or_else(|| repo.trim().trim_end_matches('/'));
    let Some(rest) = cleaned.strip_prefix("https://") else {
        return Err(ArchiveError::UnsupportedRepo(repo.to_string()));
    };
    let mut parts = rest.split('/').filter(|s| !s.is_empty());
    let host = parts
        .next()
        .ok_or_else(|| ArchiveError::UnsupportedRepo(repo.to_string()))?;
    let path_parts: Vec<&str> = parts.collect();
    if path_parts.len() < 2 {
        return Err(ArchiveError::UnsupportedRepo(repo.to_string()));
    }
    let owner_repo = path_parts.join("/");
    let repo_name = path_parts.last().copied().unwrap_or("repo");

    match host {
        "github.com" | "codeberg.org" => {
            Ok(format!("https://{host}/{owner_repo}/archive/{git_ref}.tar.gz"))
        }
        "gitlab.com" => Ok(format!(
            "https://gitlab.com/{owner_repo}/-/archive/{git_ref}/{repo_name}-{git_ref}.tar.gz"
        )),
        _ => Err(ArchiveError::UnsupportedRepo(normalize_repo_url(repo))),
    }
}

fn clean_archive_rel(raw: &Path, strip_top_dir: bool) -> Result<Option<PathBuf>, ArchiveError> {
    let mut normals = Vec::new();
    for comp in raw.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => normals.push(seg.to_os_string()),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::PathTraversal(
                    raw.to_string_lossy().to_string(),
                ));
            }
        }
    }
    let slice = if strip_top_dir {
        if normals.len() <= 1 {
            return Ok(None);
        }
        &normals[1..]
    } else {
        &normals[..]
    };
    if slice.is_empty() {
        return Ok(None);
    }
    let mut out = PathBuf::new();
    for s in slice {
        out.push(s);
    }
    Ok(Some(out))
}

fn check_symlink_stays_inside(root: &Path, link_rel: &Path, target: &Path) -> Result<(), ArchiveError> {
    if target.is_absolute() {
        return Err(ArchiveError::SymlinkEscape {
            path: link_rel.to_string_lossy().to_string(),
            target: target.to_string_lossy().to_string(),
        });
    }
    let mut stack: Vec<std::ffi::OsString> = link_rel
        .parent()
        .map(|p| {
            p.components()
                .filter_map(|c| match c {
                    Component::Normal(s) => Some(s.to_os_string()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();

    for comp in target.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(s) => stack.push(s.to_os_string()),
            Component::ParentDir => {
                if stack.pop().is_none() {
                    return Err(ArchiveError::SymlinkEscape {
                        path: link_rel.to_string_lossy().to_string(),
                        target: target.to_string_lossy().to_string(),
                    });
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::SymlinkEscape {
                    path: link_rel.to_string_lossy().to_string(),
                    target: target.to_string_lossy().to_string(),
                });
            }
        }
    }
    let _ = root;
    Ok(())
}

/// Safely unpack a `.tar.gz` byte slice in pure Rust (`flate2` rust_backend + `tar`),
/// blocking zip-slip, special device nodes, setuid bits, and symlink escapes.
pub fn extract_tar_gz_safely(
    gzip_bytes: &[u8],
    dest_dir: &Path,
    strip_top_dir: bool,
) -> Result<usize, ArchiveError> {
    fs::create_dir_all(dest_dir)?;
    let decoder = GzDecoder::new(Cursor::new(gzip_bytes));
    let mut archive = Archive::new(decoder);
    let mut count = 0usize;

    for entry_res in archive.entries()? {
        let mut entry = entry_res?;
        let entry_type = entry.header().entry_type();
        // Skip PAX/GNU extended metadata headers transparently
        if matches!(
            entry_type,
            EntryType::XGlobalHeader | EntryType::XHeader | EntryType::GNULongName | EntryType::GNULongLink
        ) {
            continue;
        }

        let raw_path = entry.path()?.into_owned();
        let Some(rel) = clean_archive_rel(&raw_path, strip_top_dir)? else {
            continue;
        };
        let out_path = dest_dir.join(&rel);

        match entry_type {
            EntryType::Directory => {
                fs::create_dir_all(&out_path)?;
            }
            EntryType::Regular | EntryType::Continuous => {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut content = Vec::new();
                entry.read_to_end(&mut content)?;
                fs::write(&out_path, &content)?;
                let mode = entry.header().mode().unwrap_or(0o644) & 0o777;
                fs::set_permissions(&out_path, fs::Permissions::from_mode(mode))?;
                count += 1;
            }
            EntryType::Symlink => {
                let target = entry
                    .link_name()?
                    .ok_or_else(|| {
                        ArchiveError::DisallowedEntryType(rel.to_string_lossy().to_string())
                    })?
                    .into_owned();
                check_symlink_stays_inside(dest_dir, &rel, &target)?;
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                if fs::symlink_metadata(&out_path).is_ok() {
                    let _ = fs::remove_file(&out_path);
                }
                symlink(&target, &out_path)?;
                count += 1;
            }
            _ => {
                return Err(ArchiveError::DisallowedEntryType(
                    rel.to_string_lossy().to_string(),
                ));
            }
        }
    }

    Ok(count)
}

/// Download and unpack a pinned source repository into `~/.local/share/0xtsoa/packages/<author>/<slug>/<ref>/`.
/// Returns immediately on cache hit.
pub fn fetch_and_extract_source(
    paths: &ZeroTsoaPaths,
    id: &str,
    source: &Source,
) -> Result<PathBuf, ArchiveError> {
    let dest = paths.packages_dir().join(id).join(&source.git_ref);
    if dest.is_dir() && fs::read_dir(&dest)?.next().is_some() {
        return Ok(dest);
    }

    let url = pinned_tarball_url(&source.repo, &source.git_ref)?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build();

    let resp = agent
        .get(&url)
        .call()
        .map_err(|e| ArchiveError::Download {
            url: url.clone(),
            message: e.to_string(),
        })?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(MAX_TARBALL_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| ArchiveError::DownloadInterrupted {
            url: url.clone(),
            message: e.to_string(),
        })?;

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let staging = dest
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".staging-{nanos}"));

    if let Err(err) = extract_tar_gz_safely(&bytes, &staging, true) {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    if dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    fs::rename(&staging, &dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use tar::{Builder, Header};
    use tempfile::TempDir;

    fn make_tar_gz(entries: &[(&str, EntryType, &[u8], Option<&str>)]) -> Vec<u8> {
        let enc = GzEncoder::new(Vec::new(), Compression::default());
        let mut tar = Builder::new(enc);
        for &(path, kind, data, link) in entries {
            let mut header = Header::new_gnu();
            header.set_entry_type(kind);
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            if let Some(target) = link {
                tar.append_link(&mut header, path, target).unwrap();
            } else {
                tar.append_data(&mut header, path, data).unwrap();
            }
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn builds_pinned_forge_tarball_urls() {
        let sha = "a".repeat(40);
        assert_eq!(
            pinned_tarball_url("https://github.com/alice/dots.git", &sha).unwrap(),
            format!("https://github.com/alice/dots/archive/{sha}.tar.gz")
        );
        assert_eq!(
            pinned_tarball_url("https://gitlab.com/org/sub/dots", &sha).unwrap(),
            format!("https://gitlab.com/org/sub/dots/-/archive/{sha}/dots-{sha}.tar.gz")
        );
        assert_eq!(
            pinned_tarball_url("https://codeberg.org/alice/dots", "v1.0.0").unwrap(),
            "https://codeberg.org/alice/dots/archive/v1.0.0.tar.gz"
        );
        assert!(matches!(
            pinned_tarball_url("https://github.com/alice/dots", "main"),
            Err(ArchiveError::UnpinnedRef(_))
        ));
    }

    #[test]
    fn extracts_safely_and_blocks_symlink_escape() {
        let tmp = TempDir::new().unwrap();
        let good = make_tar_gz(&[
            ("dots-abc/hypr/hyprland.conf", EntryType::Regular, b"monitor=,\n", None),
            ("dots-abc/hypr/current.conf", EntryType::Symlink, b"", Some("hyprland.conf")),
        ]);
        let dest = tmp.path().join("ok");
        let n = extract_tar_gz_safely(&good, &dest, true).unwrap();
        assert_eq!(n, 2);
        assert_eq!(
            fs::read_to_string(dest.join("hypr/hyprland.conf")).unwrap(),
            "monitor=,\n"
        );

        let evil_symlink = make_tar_gz(&[(
            "dots-abc/evil",
            EntryType::Symlink,
            b"",
            Some("../../etc/passwd"),
        )]);
        let err = extract_tar_gz_safely(&evil_symlink, &tmp.path().join("bad"), true).unwrap_err();
        assert!(matches!(err, ArchiveError::SymlinkEscape { .. }));
    }
}
