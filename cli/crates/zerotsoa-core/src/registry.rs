use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::deploy::atomic_write_bytes;
use crate::packages::PackageMap;
use crate::paths::ZeroTsoaPaths;
use crate::schema::{ConfigData, Source, id_from_path, validate_config};
use crate::taps::TapRegistry;

const MAX_API_BYTES: u64 = 16 * 1024 * 1024;
const USER_AGENT: &str = concat!("zerotsoa/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error("offline or connection lost while contacting '{url}': {message}\n  Hint: check your internet connection. Local commands (installed, status, diff, rollback, uninstall, validate) and cached data remain available.")]
    Http { url: String, message: String },
    #[error("offline mode active and no local cache exists at {0}.\n  Hint: connect to the internet once to populate the local cache, or pass `--registry file://<path-to-dist>`.")]
    OfflineCacheMiss(PathBuf),
    #[error("checksum mismatch for '{path}': expected {expected}, got {actual}")]
    ChecksumMismatch {
        path: String,
        expected: String,
        actual: String,
    },
    #[error("configuration '{id}' failed validation: {errors}")]
    InvalidConfig { id: String, errors: String },
    #[error("configuration '{0}' not found in registry")]
    NotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Index paired with an optional offline/fallback notice when the live registry was unreachable,
/// plus per-entry origin URLs for entries merged from custom taps.
#[derive(Debug, Clone)]
pub struct LoadedIndex {
    pub index: ApiV1Index,
    pub offline_notice: Option<String>,
    pub entry_origins: BTreeMap<String, String>,
    pub tap_warnings: Vec<String>,
}

impl LoadedIndex {
    /// Return a `RegistryClient` pointing to the exact registry or custom tap that supplied `id`.
    pub fn client_for(&self, id: &str, primary_url: &str, paths: &ZeroTsoaPaths) -> RegistryClient {
        let key = id.to_ascii_lowercase();
        if let Some(tap_url) = self.entry_origins.get(&key) {
            let slug: String = tap_url
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            RegistryClient::new_with_cache(tap_url.clone(), paths.cache_dir.join("taps").join(slug))
        } else {
            RegistryClient::new(primary_url, paths)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiV1Index {
    pub api_version: u32,
    pub registry: String,
    pub count: usize,
    pub entries: Vec<ApiV1IndexEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiV1IndexEntry {
    pub id: String,
    pub name: String,
    pub author: ApiV1Author,
    pub summary: String,
    pub license: String,
    pub category: String,
    pub wm: String,
    pub distros: Vec<String>,
    pub theme_style: String,
    pub display_server: String,
    pub tags: Vec<String>,
    pub source: ApiV1Source,
    pub version: Option<String>,
    pub updated_at: String,
    pub tier: Option<u8>,
    pub difficulty: Option<String>,
    pub install_reviewed: bool,
    pub votes: u64,
    pub stars: u64,
    pub config_path: String,
    pub config_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiV1Author {
    pub name: String,
    pub github: String,
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiV1Source {
    pub repo: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
}

#[derive(Debug, Clone, Default)]
pub struct SearchFilter {
    pub query: Option<String>,
    pub wm: Option<String>,
    pub distro: Option<String>,
    pub style: Option<String>,
    pub category: Option<String>,
    pub sort: SearchSort,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchSort {
    #[default]
    Votes,
    Stars,
    Updated,
}

pub type ManifestMap = BTreeMap<String, String>;

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn parse_manifest_sha256(text: &str) -> ManifestMap {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((hash, path)) = trimmed.split_once("  ") {
            if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                map.insert(path.trim().to_string(), hash.to_ascii_lowercase());
            }
        }
    }
    map
}

pub fn search_entries<'a>(
    index: &'a ApiV1Index,
    filter: &SearchFilter,
) -> Vec<&'a ApiV1IndexEntry> {
    let q = filter.query.as_deref().map(str::to_ascii_lowercase);
    let mut results: Vec<&ApiV1IndexEntry> = index
        .entries
        .iter()
        .filter(|e| {
            if let Some(wm) = &filter.wm {
                if !e.wm.eq_ignore_ascii_case(wm) && e.wm != "any" {
                    return false;
                }
            }
            if let Some(distro) = &filter.distro {
                if !e
                    .distros
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(distro) || d == "any")
                {
                    return false;
                }
            }
            if let Some(style) = &filter.style {
                if !e.theme_style.eq_ignore_ascii_case(style) {
                    return false;
                }
            }
            if let Some(cat) = &filter.category {
                if !e.category.eq_ignore_ascii_case(cat) {
                    return false;
                }
            }
            if let Some(q) = &q {
                let hay = format!(
                    "{} {} {} {} {} {} {} {} {} {}",
                    e.id,
                    e.name,
                    e.author.name,
                    e.author.github,
                    e.summary,
                    e.category,
                    e.wm,
                    e.theme_style,
                    e.distros.join(" "),
                    e.tags.join(" ")
                )
                .to_ascii_lowercase();
                if !q.split_whitespace().all(|tok| hay.contains(tok)) {
                    return false;
                }
            }
            true
        })
        .collect();

    match filter.sort {
        SearchSort::Votes => results.sort_by(|a, b| {
            b.votes
                .cmp(&a.votes)
                .then_with(|| b.stars.cmp(&a.stars))
                .then_with(|| a.id.cmp(&b.id))
        }),
        SearchSort::Stars => results.sort_by(|a, b| {
            b.stars
                .cmp(&a.stars)
                .then_with(|| b.votes.cmp(&a.votes))
                .then_with(|| a.id.cmp(&b.id))
        }),
        SearchSort::Updated => results.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.id.cmp(&b.id))
        }),
    }
    results
}

pub struct RegistryClient {
    base_url: String,
    cache_dir: PathBuf,
    agent: ureq::Agent,
}

impl RegistryClient {
    pub fn new(base_url: impl Into<String>, paths: &ZeroTsoaPaths) -> Self {
        Self::new_with_cache(base_url, paths.cache_dir.clone())
    }

    pub fn new_with_cache(base_url: impl Into<String>, cache_dir: PathBuf) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .user_agent(USER_AGENT)
            .build();
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            cache_dir,
            agent,
        }
    }

    fn local_root(&self) -> Option<PathBuf> {
        if let Some(path) = self.base_url.strip_prefix("file://") {
            Some(PathBuf::from(path))
        } else if self.base_url.starts_with('/') {
            Some(PathBuf::from(&self.base_url))
        } else {
            None
        }
    }

    fn fetch_bytes_cached(
        &self,
        rel_path: &str,
        cache_name: Option<&str>,
        offline: bool,
    ) -> Result<Vec<u8>, RegistryError> {
        let clean_rel = rel_path.trim_start_matches('/');
        if let Some(root) = self.local_root() {
            let full = root.join(clean_rel);
            if !full.exists() {
                return Err(RegistryError::NotFound(rel_path.to_string()));
            }
            return Ok(fs::read(full)?);
        }

        let cache_file = cache_name.map(|n| self.cache_dir.join(n));
        let etag_file = cache_name.map(|n| self.cache_dir.join(format!("{n}.etag")));

        if offline {
            if let Some(cf) = &cache_file {
                if cf.exists() {
                    return Ok(fs::read(cf)?);
                }
                return Err(RegistryError::OfflineCacheMiss(cf.clone()));
            }
            return Err(RegistryError::OfflineCacheMiss(self.cache_dir.clone()));
        }

        let url = format!("{}/{clean_rel}", self.base_url);
        let mut req = self.agent.get(&url);
        if let Some(ef) = &etag_file {
            if let Ok(etag) = fs::read_to_string(ef) {
                let trimmed = etag.trim();
                if !trimmed.is_empty() && cache_file.as_ref().is_some_and(|f| f.exists()) {
                    req = req.set("If-None-Match", trimmed);
                }
            }
        }

        match req.call() {
            Ok(resp) => {
                if resp.status() == 304 {
                    if let Some(cf) = &cache_file {
                        return Ok(fs::read(cf)?);
                    }
                }
                let etag = resp.header("etag").map(ToString::to_string);
                let mut bytes = Vec::new();
                resp.into_reader()
                    .take(MAX_API_BYTES)
                    .read_to_end(&mut bytes)?;

                if let Some(cf) = &cache_file {
                    let _ = atomic_write_bytes(cf, &bytes, 0o644);
                    if let (Some(ef), Some(tag)) = (&etag_file, etag) {
                        let _ = atomic_write_bytes(ef, tag.as_bytes(), 0o644);
                    }
                }
                Ok(bytes)
            }
            Err(ureq::Error::Status(404, _)) => Err(RegistryError::NotFound(rel_path.to_string())),
            Err(err) => Err(RegistryError::Http {
                url,
                message: err.to_string(),
            }),
        }
    }

    pub fn fetch_index(&self, offline: bool) -> Result<ApiV1Index, RegistryError> {
        let bytes = self.fetch_bytes_cached("/api/v1/index.json", Some("api-v1-index.json"), offline)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// Fetch the registry index with graceful offline fallback:
    /// 1. Live registry (or `file://` path)
    /// 2. Cached `~/.cache/0xtsoa/api-v1-index.json`
    /// 3. Local `./dist/api/v1/index.json` or `./configs/*/*.json` if running inside a local repo
    ///
    /// Always returns a clear `offline_notice` whenever live connectivity failed.
    pub fn fetch_index_resilient(&self, offline: bool) -> Result<LoadedIndex, RegistryError> {
        match self.fetch_index(offline) {
            Ok(index) => {
                let notice = if offline && self.local_root().is_none() {
                    Some("Offline mode — using local cached registry. Online downloads require internet.".to_string())
                } else {
                    None
                };
                Ok(LoadedIndex {
                    index,
                    offline_notice: notice,
                    entry_origins: BTreeMap::new(),
                    tap_warnings: Vec::new(),
                })
            }
            Err(primary_err) => {
                // Fallback 1: stale local cache
                let cache_file = self.cache_dir.join("api-v1-index.json");
                if !offline && cache_file.exists() {
                    if let Ok(bytes) = fs::read(&cache_file) {
                        if let Ok(index) = serde_json::from_slice::<ApiV1Index>(&bytes) {
                            return Ok(LoadedIndex {
                                index,
                                offline_notice: Some(format!(
                                    "Offline / connection lost ({}) — using local cache. Local browsing & uninstall still work.",
                                    short_err(&primary_err)
                                )),
                                entry_origins: BTreeMap::new(),
                                tap_warnings: Vec::new(),
                            });
                        }
                    }
                }
                // Fallback 2: local repo `dist/api/v1/index.json`
                let local_dist = PathBuf::from("dist/api/v1/index.json");
                if local_dist.is_file() {
                    if let Ok(bytes) = fs::read(&local_dist) {
                        if let Ok(index) = serde_json::from_slice::<ApiV1Index>(&bytes) {
                            return Ok(LoadedIndex {
                                index,
                                offline_notice: Some(format!(
                                    "Offline / remote registry unreachable ({}) — using local ./dist registry.",
                                    short_err(&primary_err)
                                )),
                                entry_origins: BTreeMap::new(),
                                tap_warnings: Vec::new(),
                            });
                        }
                    }
                }
                // Fallback 3: build index directly from local `./configs/*/*.json`
                let local_configs = PathBuf::from("configs");
                if local_configs.is_dir() {
                    if let Ok(index) = build_index_from_local_configs(&local_configs) {
                        if !index.entries.is_empty() {
                            let count = index.count;
                            return Ok(LoadedIndex {
                                index,
                                offline_notice: Some(format!(
                                    "Offline / remote registry unreachable ({}) — loaded {count} local configs from ./configs/.",
                                    short_err(&primary_err),
                                )),
                                entry_origins: BTreeMap::new(),
                                tap_warnings: Vec::new(),
                            });
                        }
                    }
                }
                Err(primary_err)
            }
        }
    }

    /// Fetch the primary registry index (with offline fallback) and merge any entries
    /// from custom taps registered in `taps.toml`. Primary entries win on ID collisions.
    pub fn fetch_index_with_taps(
        &self,
        paths: &ZeroTsoaPaths,
        offline: bool,
    ) -> Result<LoadedIndex, RegistryError> {
        let mut loaded = self.fetch_index_resilient(offline)?;
        let taps = TapRegistry::load(paths).unwrap_or_default();
        if taps.taps.is_empty() {
            return Ok(loaded);
        }

        let mut seen: std::collections::HashSet<String> = loaded
            .index
            .entries
            .iter()
            .map(|e| e.id.to_ascii_lowercase())
            .collect();

        for tap in &taps.taps {
            let slug: String = tap
                .url
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let tap_client = RegistryClient::new_with_cache(
                tap.url.clone(),
                paths.cache_dir.join("taps").join(slug),
            );
            match tap_client.fetch_index(offline) {
                Ok(tap_index) => {
                    for entry in tap_index.entries {
                        let key = entry.id.to_ascii_lowercase();
                        if seen.insert(key.clone()) {
                            loaded.entry_origins.insert(key, tap.url.clone());
                            loaded.index.entries.push(entry);
                        }
                    }
                }
                Err(e) => {
                    loaded.tap_warnings.push(format!(
                        "Tap '{}' ({}) unreachable: {}",
                        tap.name,
                        tap.url,
                        short_err(&e)
                    ));
                }
            }
        }

        loaded.index.count = loaded.index.entries.len();
        Ok(loaded)
    }

    pub fn fetch_manifest(&self, offline: bool) -> Result<ManifestMap, RegistryError> {
        let bytes = self.fetch_bytes_cached(
            "/api/v1/manifest.sha256",
            Some("api-v1-manifest.sha256"),
            offline,
        )?;
        let text = String::from_utf8_lossy(&bytes);
        Ok(parse_manifest_sha256(&text))
    }

    pub fn fetch_packages(&self, offline: bool) -> Result<PackageMap, RegistryError> {
        let bytes = self.fetch_bytes_cached(
            "/api/v1/packages.json",
            Some("api-v1-packages.json"),
            offline,
        )?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// Fetch `/configs/<author>/<slug>/config.json`, verify its SHA-256 digest when provided,
    /// and validate schema invariants before returning. Falls back to local cache / local `configs/`
    /// when offline.
    pub fn fetch_config_verified(
        &self,
        id: &str,
        expected_sha256: Option<&str>,
        offline: bool,
    ) -> Result<ConfigData, RegistryError> {
        let rel = format!("/configs/{id}/config.json");
        let cache_key = format!("configs/{}.json", id.replace('/', "__"));
        let bytes = match self.fetch_bytes_cached(&rel, Some(&cache_key), offline) {
            Ok(b) => b,
            Err(err) => {
                // Local fallbacks when offline / connection lost
                let cached = self.cache_dir.join(&cache_key);
                if cached.is_file() {
                    fs::read(cached)?
                } else {
                    let local_dist = PathBuf::from("dist").join(rel.trim_start_matches('/'));
                    let local_cfg = PathBuf::from("configs").join(format!("{id}.json"));
                    if local_dist.is_file() {
                        fs::read(local_dist)?
                    } else if local_cfg.is_file() {
                        fs::read(local_cfg)?
                    } else {
                        return Err(err);
                    }
                }
            }
        };

        if let Some(expected) = expected_sha256 {
            let actual = sha256_hex(&bytes);
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(RegistryError::ChecksumMismatch {
                    path: rel,
                    expected: expected.to_string(),
                    actual,
                });
            }
        }

        let data: ConfigData = serde_json::from_slice(&bytes)?;
        let author = id.split('/').next();
        let errors = validate_config(&data, author);
        if !errors.is_empty() {
            return Err(RegistryError::InvalidConfig {
                id: id.to_string(),
                errors: errors.join("; "),
            });
        }
        Ok(data)
    }
}

/// Helper to locate a local `dist/` directory for file-based registry tests.
pub fn file_registry_url(dir: &Path) -> String {
    format!("file://{}", dir.display())
}

fn short_err(err: &RegistryError) -> String {
    match err {
        RegistryError::Http { message, .. } => {
            message.lines().next().unwrap_or("connection lost").chars().take(72).collect()
        }
        RegistryError::NotFound(_) => "endpoint unavailable".to_string(),
        RegistryError::OfflineCacheMiss(_) => "offline".to_string(),
        other => other.to_string().lines().next().unwrap_or("error").chars().take(72).collect(),
    }
}

/// Build an offline `ApiV1Index` directly from a local `configs/<author>/<slug>.json` directory.
pub fn build_index_from_local_configs(configs_dir: &Path) -> Result<ApiV1Index, RegistryError> {
    let mut entries = Vec::new();
    for entry in walkdir::WalkDir::new(configs_dir)
        .min_depth(2)
        .max_depth(2)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file()
            || entry.path().extension().and_then(|e| e.to_str()) != Some("json")
        {
            continue;
        }
        let Some(parsed_id) = id_from_path(entry.path()) else {
            continue;
        };
        let Ok(bytes) = fs::read(entry.path()) else {
            continue;
        };
        let Ok(data) = serde_json::from_slice::<ConfigData>(&bytes) else {
            continue;
        };
        let sha = sha256_hex(&bytes);
        entries.push(ApiV1IndexEntry {
            id: parsed_id.id.clone(),
            name: data.name,
            author: ApiV1Author {
                name: data.author.name,
                github: data.author.github,
                verified: data.author.verified.is_some(),
            },
            summary: data.summary,
            license: data.license,
            category: data.category,
            wm: data.wm,
            distros: data.distros,
            theme_style: data.theme_style,
            display_server: data.display_server,
            tags: data.tags,
            source: ApiV1Source {
                repo: data.source.repo,
                git_ref: data.source.git_ref,
            },
            version: data.version,
            updated_at: data.updated_at,
            tier: if data.deploy.is_some() { Some(1) } else { Some(2) },
            difficulty: None,
            install_reviewed: data.review.is_some_and(|r| r.install_reviewed),
            votes: 0,
            stars: 0,
            config_path: format!("/configs/{}/config.json", parsed_id.id),
            config_sha256: sha,
        });
    }
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(ApiV1Index {
        api_version: 1,
        registry: "local://configs".to_string(),
        count: entries.len(),
        entries,
    })
}

/// Build a raw pinned file URL for GitHub, GitLab, or Codeberg repositories.
pub fn raw_file_url(source: &Source, rel_path: &str) -> Option<String> {
    let repo = source.repo.trim_end_matches('/').trim_end_matches(".git");
    let clean_rel = rel_path.trim_start_matches('/');
    if let Some(rest) = repo.strip_prefix("https://github.com/") {
        return Some(format!(
            "https://raw.githubusercontent.com/{rest}/{}/{clean_rel}",
            source.git_ref
        ));
    }
    if let Some(rest) = repo.strip_prefix("https://gitlab.com/") {
        return Some(format!(
            "https://gitlab.com/{rest}/-/raw/{}/{clean_rel}",
            source.git_ref
        ));
    }
    if let Some(rest) = repo.strip_prefix("https://codeberg.org/") {
        return Some(format!(
            "https://codeberg.org/{rest}/raw/commit/{}/{clean_rel}",
            source.git_ref
        ));
    }
    None
}

/// Fetch the pinned upstream README markdown text for `zerotsoa info --readme`.
pub fn fetch_source_readme(source: &Source) -> Result<String, RegistryError> {
    let readme = if source.readme.trim().is_empty() {
        "README.md"
    } else {
        source.readme.trim()
    };
    let Some(url) = raw_file_url(source, readme) else {
        return Err(RegistryError::NotFound(format!(
            "unsupported git forge for raw README: {}",
            source.repo
        )));
    };
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build();
    let resp = agent.get(&url).call().map_err(|e| RegistryError::Http {
        url: url.clone(),
        message: e.to_string(),
    })?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(2 * 1024 * 1024)
        .read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Check that a URL returns HTTP 2xx/3xx (used by `zerotsoa validate --network`).
pub fn check_url_reachable(url: &str) -> Result<u16, RegistryError> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .build();
    match agent.head(url).call() {
        Ok(resp) => Ok(resp.status()),
        Err(ureq::Error::Status(405, _)) | Err(ureq::Error::Status(403, _)) => {
            let resp = agent.get(url).call().map_err(|e| RegistryError::Http {
                url: url.to_string(),
                message: e.to_string(),
            })?;
            Ok(resp.status())
        }
        Err(e) => Err(RegistryError::Http {
            url: url.to_string(),
            message: e.to_string(),
        }),
    }
}

/// Download a remote file (up to 4 MiB) and return its lowercase SHA-256 hex digest
/// (used by `zerotsoa validate --scripts`).
pub fn fetch_url_sha256(url: &str) -> Result<String, RegistryError> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build();
    let resp = agent.get(url).call().map_err(|e| RegistryError::Http {
        url: url.to_string(),
        message: e.to_string(),
    })?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut buf)?;
    Ok(sha256_hex(&buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn verifies_local_file_registry_and_detects_checksum_mismatch() {
        let tmp = TempDir::new().unwrap();
        let dist = tmp.path().join("dist");
        let home = tmp.path().join("home");
        fs::create_dir_all(dist.join("api/v1")).unwrap();
        fs::create_dir_all(dist.join("configs/alice/hypr-dots")).unwrap();
        fs::create_dir_all(&home).unwrap();

        let cfg_json = serde_json::json!({
            "name": "Alice Hyprland",
            "author": { "name": "alice", "github": "alice" },
            "summary": "Reproducible declarative Hyprland configuration.",
            "license": "MIT",
            "updatedAt": "2026-12-07",
            "distros": ["arch", "fedora"],
            "category": "dotfiles",
            "wm": "hyprland",
            "themeStyle": "catppuccin",
            "displayServer": "wayland",
            "tags": ["waybar"],
            "screenshots": [{ "url": "/screenshots/fallback-terminal.svg", "alt": "Preview" }],
            "source": { "repo": "https://github.com/alice/dots", "ref": "a".repeat(40) },
            "deploy": { "mappings": [{ "from": "hypr", "to": "~/.config/hypr" }] }
        });
        let cfg_bytes = format!("{}\n", serde_json::to_string_pretty(&cfg_json).unwrap());
        let cfg_sha = sha256_hex(cfg_bytes.as_bytes());
        fs::write(dist.join("configs/alice/hypr-dots/config.json"), &cfg_bytes).unwrap();

        let index_json = serde_json::json!({
            "apiVersion": 1,
            "registry": "https://0xtsoa.dev",
            "count": 1,
            "entries": [{
                "id": "alice/hypr-dots",
                "name": "Alice Hyprland",
                "author": { "name": "alice", "github": "alice", "verified": true },
                "summary": "Reproducible declarative Hyprland configuration.",
                "license": "MIT",
                "category": "dotfiles",
                "wm": "hyprland",
                "distros": ["arch", "fedora"],
                "themeStyle": "catppuccin",
                "displayServer": "wayland",
                "tags": ["waybar"],
                "source": { "repo": "https://github.com/alice/dots", "ref": "a".repeat(40) },
                "version": null,
                "updatedAt": "2026-12-07",
                "tier": 1,
                "difficulty": "easy",
                "installReviewed": true,
                "votes": 42,
                "stars": 120,
                "configPath": "/configs/alice/hypr-dots/config.json",
                "configSha256": cfg_sha
            }]
        });
        fs::write(
            dist.join("api/v1/index.json"),
            serde_json::to_vec_pretty(&index_json).unwrap(),
        )
        .unwrap();

        let paths = ZeroTsoaPaths::for_testing(&home);
        let client = RegistryClient::new(file_registry_url(&dist), &paths);

        let index = client.fetch_index(false).unwrap();
        assert_eq!(index.count, 1);

        let hits = search_entries(
            &index,
            &SearchFilter {
                query: Some("hypr".to_string()),
                distro: Some("fedora".to_string()),
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "alice/hypr-dots");

        let cfg = client
            .fetch_config_verified("alice/hypr-dots", Some(&hits[0].config_sha256), false)
            .unwrap();
        assert_eq!(cfg.name, "Alice Hyprland");

        let bad = client.fetch_config_verified("alice/hypr-dots", Some(&"0".repeat(64)), false);
        assert!(matches!(bad, Err(RegistryError::ChecksumMismatch { .. })));

        // Custom tap merge test: add a second local file:// registry tap with a unique entry
        let tap_dist = tmp.path().join("tap-dist");
        fs::create_dir_all(tap_dist.join("api/v1")).unwrap();
        fs::create_dir_all(tap_dist.join("configs/bob/sway-tap")).unwrap();
        let tap_cfg_json = serde_json::json!({
            "name": "Bob Tap Sway",
            "author": { "name": "bob", "github": "bob" },
            "summary": "Custom tap Sway configuration.",
            "license": "MIT",
            "category": "dotfiles",
            "wm": "sway",
            "distros": ["any"],
            "themeStyle": "minimalist",
            "displayServer": "wayland",
            "tags": ["tap"],
            "source": { "repo": "https://github.com/bob/sway-tap", "ref": "b".repeat(40), "readme": "README.md" },
            "updatedAt": "2026-12-08",
            "screenshots": [{ "url": "https://raw.githubusercontent.com/bob/sway-tap/main/preview.png", "alt": "Preview" }],
            "deploy": { "strategy": "copy", "mappings": [{ "from": "sway", "to": "~/.config/sway" }] }
        });
        let tap_cfg_bytes = serde_json::to_vec_pretty(&tap_cfg_json).unwrap();
        let tap_cfg_sha = sha256_hex(&tap_cfg_bytes);
        fs::write(tap_dist.join("configs/bob/sway-tap/config.json"), &tap_cfg_bytes).unwrap();
        let tap_index_json = serde_json::json!({
            "apiVersion": 1,
            "registry": file_registry_url(&tap_dist),
            "count": 1,
            "entries": [{
                "id": "bob/sway-tap",
                "name": "Bob Tap Sway",
                "author": { "name": "bob", "github": "bob", "verified": false },
                "summary": "Custom tap Sway configuration.",
                "license": "MIT",
                "category": "dotfiles",
                "wm": "sway",
                "distros": ["any"],
                "themeStyle": "minimalist",
                "displayServer": "wayland",
                "tags": ["tap"],
                "source": { "repo": "https://github.com/bob/sway-tap", "ref": "b".repeat(40) },
                "version": null,
                "updatedAt": "2026-12-08",
                "tier": 1,
                "difficulty": "easy",
                "installReviewed": false,
                "votes": 5,
                "stars": 10,
                "configPath": "/configs/bob/sway-tap/config.json",
                "configSha256": tap_cfg_sha
            }]
        });
        fs::write(
            tap_dist.join("api/v1/index.json"),
            serde_json::to_vec_pretty(&tap_index_json).unwrap(),
        )
        .unwrap();

        let mut taps = TapRegistry::default();
        taps.add(&file_registry_url(&tap_dist)).unwrap();
        taps.save(&paths).unwrap();

        let merged = client.fetch_index_with_taps(&paths, false).unwrap();
        assert_eq!(merged.index.count, 2);
        let tap_client = merged.client_for("bob/sway-tap", &file_registry_url(&dist), &paths);
        let fetched_tap_cfg = tap_client
            .fetch_config_verified("bob/sway-tap", Some(&tap_cfg_sha), false)
            .unwrap();
        assert_eq!(fetched_tap_cfg.name, "Bob Tap Sway");
    }
}
