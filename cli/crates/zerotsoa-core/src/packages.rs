use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageMap {
    pub version: u32,
    pub packages: BTreeMap<String, BTreeMap<String, Option<Vec<String>>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslatedPackage {
    /// Mapped to one or more packages on the target distro.
    Mapped(Vec<String>),
    /// Explicitly unavailable in the target distro's official repos.
    Unavailable,
    /// Not listed in `packages.json`; falls back to canonical name.
    Unmapped(String),
}

impl PackageMap {
    /// Resolve a canonical package name to the target distro, applying distro-family
    /// fallbacks (`endeavouros`/`manjaro` -> `arch`, `mint` -> `ubuntu` -> `debian`).
    pub fn translate(&self, canonical: &str, distro: &str) -> TranslatedPackage {
        let Some(entry) = self.packages.get(canonical) else {
            return TranslatedPackage::Unmapped(canonical.to_string());
        };

        let chain: &[&str] = match distro {
            "endeavouros" | "manjaro" => &[distro, "arch"],
            "mint" => &["mint", "ubuntu", "debian"],
            "ubuntu" => &["ubuntu", "debian"],
            other => &[other],
        };

        for candidate in chain {
            if let Some(value) = entry.get(*candidate) {
                return match value {
                    Some(pkgs) => TranslatedPackage::Mapped(pkgs.clone()),
                    None => TranslatedPackage::Unavailable,
                };
            }
        }

        TranslatedPackage::Unmapped(canonical.to_string())
    }
}

/// Parse `/etc/os-release` content into `(ID, ID_LIKE)`.
pub fn parse_os_release(content: &str) -> (String, Vec<String>) {
    let mut id = "unknown".to_string();
    let mut id_like = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(v) = trimmed.strip_prefix("ID=") {
            id = v.trim_matches('"').trim_matches('\'').to_ascii_lowercase();
        } else if let Some(v) = trimmed.strip_prefix("ID_LIKE=") {
            id_like = v
                .trim_matches('"')
                .trim_matches('\'')
                .split_whitespace()
                .map(str::to_ascii_lowercase)
                .collect();
        }
    }
    (id, id_like)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_registry_packages_and_translates_distros() {
        let raw = include_str!("../../../../registry/packages.json");
        let map: PackageMap = serde_json::from_str(raw).unwrap();
        assert_eq!(map.version, 1);

        assert_eq!(
            map.translate("swaync", "fedora"),
            TranslatedPackage::Mapped(vec!["SwayNotificationCenter".to_string()])
        );
        assert_eq!(
            map.translate("ttf-jetbrains-mono-nerd", "mint"),
            TranslatedPackage::Mapped(vec!["fonts-jetbrains-mono".to_string()])
        );
        assert_eq!(
            map.translate("adw-gtk-theme", "debian"),
            TranslatedPackage::Unavailable
        );
        assert_eq!(
            map.translate("hyprland", "endeavouros"),
            TranslatedPackage::Mapped(vec!["hyprland".to_string()])
        );
    }

    #[test]
    fn parses_os_release_fields() {
        let sample = "NAME=\"EndeavourOS\"\nID=endeavouros\nID_LIKE=\"arch\"\n";
        let (id, like) = parse_os_release(sample);
        assert_eq!(id, "endeavouros");
        assert_eq!(like, vec!["arch"]);
    }
}
