use std::fs;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::deploy::atomic_write_bytes;
use crate::paths::ZeroTsoaPaths;

#[derive(Debug, Error)]
pub enum TapError {
    #[error("invalid tap '{0}': expected an https:// URL or <owner>/<repo> slug")]
    InvalidTap(String),
    #[error("tap '{0}' is already registered")]
    AlreadyExists(String),
    #[error("tap '{0}' not found")]
    NotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("toml parse error: {0}")]
    TomlDe(#[from] toml::de::Error),
    #[error("toml encode error: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("deploy error: {0}")]
    Deploy(#[from] crate::deploy::DeployError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapEntry {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TapRegistry {
    pub version: u32,
    #[serde(default)]
    pub taps: Vec<TapEntry>,
}

impl Default for TapRegistry {
    fn default() -> Self {
        Self {
            version: 1,
            taps: Vec::new(),
        }
    }
}

/// Normalize either `owner/repo` or `https://...` into `(name, url)`.
pub fn parse_tap_spec(spec: &str) -> Result<TapEntry, TapError> {
    let trimmed = spec.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(TapError::InvalidTap(spec.to_string()));
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("file://") {
        let name = trimmed
            .trim_start_matches("https://")
            .trim_start_matches("file://")
            .to_string();
        return Ok(TapEntry {
            name,
            url: trimmed.to_string(),
        });
    }
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts.len() == 2 && parts.iter().all(|p| !p.is_empty() && !p.contains(' ')) {
        let url = format!("https://{}.github.io/{}", parts[0], parts[1]);
        return Ok(TapEntry {
            name: trimmed.to_string(),
            url,
        });
    }
    Err(TapError::InvalidTap(spec.to_string()))
}

impl TapRegistry {
    pub fn load(paths: &ZeroTsoaPaths) -> Result<Self, TapError> {
        let file = paths.taps_file();
        if !file.exists() {
            return Ok(Self::default());
        }
        Ok(toml::from_str(&fs::read_to_string(file)?)?)
    }

    pub fn save(&self, paths: &ZeroTsoaPaths) -> Result<(), TapError> {
        let encoded = toml::to_string_pretty(self)?;
        atomic_write_bytes(&paths.taps_file(), encoded.as_bytes(), 0o644)?;
        Ok(())
    }

    pub fn add(&mut self, spec: &str) -> Result<TapEntry, TapError> {
        let entry = parse_tap_spec(spec)?;
        if self
            .taps
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(&entry.name) || t.url == entry.url)
        {
            return Err(TapError::AlreadyExists(entry.name));
        }
        self.taps.push(entry.clone());
        Ok(entry)
    }

    pub fn remove(&mut self, name_or_url: &str) -> Result<TapEntry, TapError> {
        let target = name_or_url.trim().trim_end_matches('/');
        let Some(pos) = self
            .taps
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(target) || t.url == target)
        else {
            return Err(TapError::NotFound(target.to_string()));
        };
        Ok(self.taps.remove(pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn adds_lists_and_removes_taps() {
        let tmp = TempDir::new().unwrap();
        let paths = ZeroTsoaPaths::for_testing(tmp.path());

        let mut reg = TapRegistry::load(&paths).unwrap();
        let added = reg.add("alice/custom-rices").unwrap();
        assert_eq!(added.name, "alice/custom-rices");
        assert_eq!(added.url, "https://alice.github.io/custom-rices");
        reg.save(&paths).unwrap();

        let mut reloaded = TapRegistry::load(&paths).unwrap();
        assert_eq!(reloaded.taps.len(), 1);
        assert!(matches!(
            reloaded.add("alice/custom-rices"),
            Err(TapError::AlreadyExists(_))
        ));

        let removed = reloaded.remove("alice/custom-rices").unwrap();
        assert_eq!(removed.name, "alice/custom-rices");
        reloaded.save(&paths).unwrap();
        assert!(TapRegistry::load(&paths).unwrap().taps.is_empty());
    }
}
