use std::env;
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::commands::{InstallAction, classify_command};
use crate::packages::{PackageMap, TranslatedPackage};
use crate::registry::ApiV1IndexEntry;
use crate::schema::ConfigData;

const ARCH_FAMILY: &[&str] = &["arch", "endeavouros", "manjaro"];
const DEBIAN_FAMILY: &[&str] = &["debian", "ubuntu", "mint", "pop", "kali"];
const RPM_FAMILY: &[&str] = &["fedora", "rhel", "centos", "rocky", "almalinux", "nobara"];

#[derive(Debug, Clone, Serialize)]
pub struct HostProfile {
    pub os_name: String,
    pub os_version: String,
    pub os_pretty: String,
    pub distro_id: String,
    pub distro_like: Vec<String>,
    pub display_server: String,
    pub current_wm: Option<String>,
    pub package_managers: Vec<String>,
}

impl HostProfile {
    /// Clean short version label for the TUI footer bar (e.g. "Ubuntu 24.04" or "Arch Linux").
    pub fn os_version_label(&self) -> String {
        if self.os_version.is_empty() || self.os_name.contains(&self.os_version) {
            self.os_name.clone()
        } else {
            format!("{} {}", self.os_name, self.os_version)
        }
    }

    /// Concise beginner-friendly description (kept separate from the OS name line).
    pub fn description_line(&self) -> String {
        let session = match (&self.current_wm, self.display_server.as_str()) {
            (Some(wm), "wayland") => format!("Wayland ({wm})"),
            (Some(wm), "x11") => format!("X11 ({wm})"),
            (None, "wayland") => "Wayland session".to_string(),
            (None, "x11") => "X11 session".to_string(),
            _ => "Terminal / TTY session".to_string(),
        };
        let pm = self
            .package_managers
            .first()
            .cloned()
            .unwrap_or_else(|| "no package manager detected".to_string());
        format!("{session} · package manager: {pm}")
    }

    pub fn is_arch_family(&self) -> bool {
        ARCH_FAMILY.contains(&self.distro_id.as_str())
            || self
                .distro_like
                .iter()
                .any(|d| ARCH_FAMILY.contains(&d.as_str()))
    }

    pub fn matches_distro(&self, target: &str) -> bool {
        let t = target.to_ascii_lowercase();
        if t == "any" || t == self.distro_id {
            return true;
        }
        if self.distro_like.iter().any(|l| l == &t) {
            return true;
        }
        if ARCH_FAMILY.contains(&t.as_str()) && self.is_arch_family() {
            return true;
        }
        if DEBIAN_FAMILY.contains(&t.as_str())
            && (DEBIAN_FAMILY.contains(&self.distro_id.as_str())
                || self
                    .distro_like
                    .iter()
                    .any(|d| DEBIAN_FAMILY.contains(&d.as_str())))
        {
            return true;
        }
        if RPM_FAMILY.contains(&t.as_str())
            && (RPM_FAMILY.contains(&self.distro_id.as_str())
                || self
                    .distro_like
                    .iter()
                    .any(|d| RPM_FAMILY.contains(&d.as_str())))
        {
            return true;
        }
        false
    }

    /// Build a synthetic host profile for `--distro <id>` simulation or testing.
    pub fn simulated(distro_id: &str, display_server: &str) -> Self {
        let id = distro_id.to_ascii_lowercase();
        let (name, like, pms) = match id.as_str() {
            "arch" => ("Arch Linux", vec![], vec!["pacman", "paru"]),
            "endeavouros" => ("EndeavourOS", vec!["arch"], vec!["pacman", "yay"]),
            "manjaro" => ("Manjaro Linux", vec!["arch"], vec!["pacman"]),
            "fedora" => ("Fedora Linux", vec![], vec!["dnf"]),
            "ubuntu" => ("Ubuntu", vec!["debian"], vec!["apt-get"]),
            "debian" => ("Debian GNU/Linux", vec![], vec!["apt-get"]),
            "mint" => ("Linux Mint", vec!["ubuntu", "debian"], vec!["apt-get"]),
            "nixos" => ("NixOS", vec![], vec!["nix-env"]),
            "void" => ("Void Linux", vec![], vec!["xbps-install"]),
            "opensuse" => ("openSUSE", vec!["suse"], vec!["zypper"]),
            "alpine" => ("Alpine Linux", vec![], vec!["apk"]),
            "gentoo" => ("Gentoo", vec![], vec!["emerge"]),
            _ => ("Linux", vec![], vec![]),
        };
        Self {
            os_name: name.to_string(),
            os_version: String::new(),
            os_pretty: name.to_string(),
            distro_id: id,
            distro_like: like.into_iter().map(ToString::to_string).collect(),
            display_server: display_server.to_string(),
            current_wm: None,
            package_managers: pms.into_iter().map(ToString::to_string).collect(),
        }
    }
}

fn command_in_path(name: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| {
        let candidate = dir.join(name);
        candidate.is_file()
    })
}

fn parse_os_release_full(content: &str) -> (String, String, String, String, Vec<String>) {
    let mut name = String::new();
    let mut version = String::new();
    let mut pretty = String::new();
    let mut id = "unknown".to_string();
    let mut like = Vec::new();

    for line in content.lines() {
        let t = line.trim();
        let unquote = |v: &str| v.trim().trim_matches('"').trim_matches('\'').to_string();
        if let Some(v) = t.strip_prefix("NAME=") {
            name = unquote(v);
        } else if let Some(v) = t.strip_prefix("VERSION_ID=") {
            version = unquote(v);
        } else if let Some(v) = t.strip_prefix("PRETTY_NAME=") {
            pretty = unquote(v);
        } else if let Some(v) = t.strip_prefix("ID=") {
            id = unquote(v).to_ascii_lowercase();
        } else if let Some(v) = t.strip_prefix("ID_LIKE=") {
            like = unquote(v)
                .split_whitespace()
                .map(str::to_ascii_lowercase)
                .collect();
        }
    }

    if name.is_empty() {
        name = if !pretty.is_empty() {
            pretty.clone()
        } else {
            id.clone()
        };
    }
    if pretty.is_empty() {
        pretty = if version.is_empty() {
            name.clone()
        } else {
            format!("{name} {version}")
        };
    }
    (name, version, pretty, id, like)
}

fn detect_wm_from_env() -> Option<String> {
    let raw = env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| env::var("DESKTOP_SESSION"))
        .ok()?;
    let lower = raw.to_ascii_lowercase();
    for key in [
        "hyprland", "sway", "niri", "river", "wayfire", "labwc", "i3", "bspwm", "awesome",
        "qtile", "xmonad", "dwm", "openbox", "gnome", "kde", "plasma", "xfce", "cinnamon",
        "cosmic",
    ] {
        if lower.contains(key) {
            return Some(if key == "plasma" {
                "kde".to_string()
            } else {
                key.to_string()
            });
        }
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Detect the current laptop's OS, version, display server, WM/DE, and package managers.
pub fn detect_host_profile() -> HostProfile {
    let os_raw = fs::read_to_string(Path::new("/etc/os-release")).unwrap_or_default();
    let (os_name, os_version, os_pretty, distro_id, distro_like) = parse_os_release_full(&os_raw);

    let display_server = if env::var_os("WAYLAND_DISPLAY").is_some()
        || env::var("XDG_SESSION_TYPE")
            .is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
    {
        "wayland".to_string()
    } else if env::var_os("DISPLAY").is_some()
        || env::var("XDG_SESSION_TYPE")
            .is_ok_and(|s| s.eq_ignore_ascii_case("x11"))
    {
        "x11".to_string()
    } else {
        "tty".to_string()
    };

    let current_wm = detect_wm_from_env();
    let package_managers = [
        "pacman",
        "paru",
        "yay",
        "apt-get",
        "dnf",
        "zypper",
        "xbps-install",
        "apk",
        "emerge",
        "nix-env",
    ]
    .into_iter()
    .filter(|pm| command_in_path(pm))
    .map(ToString::to_string)
    .collect();

    HostProfile {
        os_name,
        os_version,
        os_pretty,
        distro_id,
        distro_like,
        display_server,
        current_wm,
        package_managers,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CompatLevel {
    Compatible,
    Partial,
    Incompatible,
}

impl CompatLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Compatible => "Compatible",
            Self::Partial => "Partial",
            Self::Incompatible => "Incompatible",
        }
    }

    pub fn is_usable(self) -> bool {
        !matches!(self, Self::Incompatible)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CompatReport {
    pub id: String,
    pub level: CompatLevel,
    pub os_match: bool,
    pub display_server_match: bool,
    pub reasons: Vec<String>,
    pub summary: String,
}

/// Fast index-level compatibility evaluation (used to filter the TUI & search list live).
pub fn evaluate_index_entry(host: &HostProfile, entry: &ApiV1IndexEntry) -> CompatReport {
    let mut reasons = Vec::new();
    let mut level = CompatLevel::Compatible;

    let os_match = entry.distros.iter().any(|d| host.matches_distro(d));
    let nixos_only = entry.distros.len() == 1 && entry.distros[0] == "nixos";
    let arch_only = !entry.distros.is_empty()
        && entry
            .distros
            .iter()
            .all(|d| ARCH_FAMILY.contains(&d.as_str()));

    if os_match {
        if entry.distros.iter().any(|d| d == "any") {
            reasons.push(format!("Distro-independent (works on {})", host.os_version_label()));
        } else {
            reasons.push(format!("Tested on {}", host.os_version_label()));
        }
    } else if nixos_only {
        level = CompatLevel::Incompatible;
        reasons.push(format!(
            "NixOS-only configuration (your OS is {})",
            host.os_version_label()
        ));
    } else if arch_only && matches!(entry.category.as_str(), "dotfiles" | "wm" | "login" | "boot") {
        level = CompatLevel::Incompatible;
        reasons.push(format!(
            "Built for Arch-based distros ({}), not {}",
            entry.distros.join(", "),
            host.os_version_label()
        ));
    } else {
        level = CompatLevel::Partial;
        reasons.push(format!(
            "Tested on {} (not explicitly verified on {})",
            entry.distros.join(", "),
            host.os_version_label()
        ));
    }

    let display_server_match = entry.display_server == "both"
        || host.display_server == "tty"
        || entry.display_server == host.display_server;

    if display_server_match {
        if host.display_server == "tty" && entry.display_server != "both" {
            reasons.push(format!(
                "Targets {} (TTY session detected — start session after install)",
                entry.display_server
            ));
        } else if entry.display_server != "both" {
            reasons.push(format!("Matches {} display server", entry.display_server));
        }
    } else {
        if level == CompatLevel::Compatible {
            level = CompatLevel::Partial;
        }
        reasons.push(format!(
            "Targets {}, while your current session is {}",
            entry.display_server, host.display_server
        ));
    }

    if let Some(wm) = &host.current_wm {
        if wm.eq_ignore_ascii_case(&entry.wm) {
            reasons.push(format!("Matches your running {wm} environment"));
        }
    }

    let summary = format!(
        "{} with {} — {}",
        level.label(),
        host.os_version_label(),
        reasons
            .first()
            .map(String::as_str)
            .unwrap_or("checked")
    );

    CompatReport {
        id: entry.id.clone(),
        level,
        os_match,
        display_server_match,
        reasons,
        summary,
    }
}

/// Deep config-level compatibility check inspecting actual packages, AUR usage, and distro translation.
pub fn evaluate_full_config(
    host: &HostProfile,
    id: &str,
    cfg: &ConfigData,
    pkg_map: Option<&PackageMap>,
) -> CompatReport {
    let mut reasons = Vec::new();
    let mut level = CompatLevel::Compatible;

    let os_match = cfg.distros.iter().any(|d| host.matches_distro(d));
    let nixos_only = cfg.distros.len() == 1 && cfg.distros[0] == "nixos";
    let arch_only = !cfg.distros.is_empty()
        && cfg
            .distros
            .iter()
            .all(|d| ARCH_FAMILY.contains(&d.as_str()));

    if os_match {
        reasons.push(format!("Distro supported ({})", host.os_version_label()));
    } else if nixos_only {
        level = CompatLevel::Incompatible;
        reasons.push(format!("Requires NixOS (detected {})", host.os_version_label()));
    } else if arch_only && matches!(cfg.category.as_str(), "dotfiles" | "wm" | "login" | "boot") {
        level = CompatLevel::Incompatible;
        reasons.push(format!(
            "Arch-specific setup ({}), not {}",
            cfg.distros.join(", "),
            host.os_version_label()
        ));
    } else {
        level = CompatLevel::Partial;
        reasons.push(format!(
            "Tested on {} (may need manual package mapping on {})",
            cfg.distros.join(", "),
            host.os_version_label()
        ));
    }

    let display_server_match = cfg.display_server == "both"
        || host.display_server == "tty"
        || cfg.display_server == host.display_server;
    if !display_server_match {
        if level == CompatLevel::Compatible {
            level = CompatLevel::Partial;
        }
        reasons.push(format!(
            "Targets {} (current session is {})",
            cfg.display_server, host.display_server
        ));
    } else if cfg.display_server != "both" {
        reasons.push(format!("Display server compatible ({})", cfg.display_server));
    }

    // Deep package & AUR audit across install.steps and deploy.packages
    let mut aur_pkgs = Vec::new();
    let mut native_pkgs = Vec::new();
    if let Some(install) = &cfg.install {
        for step in &install.steps {
            for cmd in &step.commands {
                for action in classify_command(cmd, &cfg.source) {
                    if let InstallAction::Package { packages, aur } = action {
                        if aur {
                            aur_pkgs.extend(packages);
                        } else {
                            native_pkgs.extend(packages);
                        }
                    }
                }
            }
        }
    }
    if let Some(deploy) = &cfg.deploy {
        if let Some(pkgs) = &deploy.packages {
            if let Some(aur) = pkgs.get("aur") {
                aur_pkgs.extend(aur.iter().cloned());
            }
            if let Some(common) = pkgs.get("common") {
                native_pkgs.extend(common.iter().cloned());
            }
        }
    }

    if !aur_pkgs.is_empty() && !host.is_arch_family() {
        level = if cfg.category == "dotfiles" || cfg.category == "wm" {
            CompatLevel::Incompatible
        } else {
            CompatLevel::Partial
        };
        reasons.push(format!(
            "Uses Arch AUR packages ({}) unavailable on {}",
            aur_pkgs.join(", "),
            host.os_version_label()
        ));
    } else if !aur_pkgs.is_empty()
        && !host
            .package_managers
            .iter()
            .any(|pm| pm == "yay" || pm == "paru")
    {
        if level == CompatLevel::Compatible {
            level = CompatLevel::Partial;
        }
        reasons.push("Requires an AUR helper (install yay or paru first)".to_string());
    }

    if let Some(map) = pkg_map {
        let mut unavailable = Vec::new();
        for p in &native_pkgs {
            if map.translate(p, &host.distro_id) == TranslatedPackage::Unavailable {
                unavailable.push(p.clone());
            }
        }
        if !unavailable.is_empty() {
            if level == CompatLevel::Compatible {
                level = CompatLevel::Partial;
            }
            reasons.push(format!(
                "Packages not in official {} repos: {}",
                host.distro_id,
                unavailable.join(", ")
            ));
        }
    }

    let summary = format!("{} with {}", level.label(), host.os_version_label());

    CompatReport {
        id: id.to_string(),
        level,
        os_match,
        display_server_match,
        reasons,
        summary,
    }
}

/// Reference distros audited by the Compatibility Bot on every PR and registry audit.
pub const MATRIX_DISTROS: &[&str] = &["arch", "fedora", "ubuntu", "debian", "nixos", "void"];

#[derive(Debug, Clone, Serialize)]
pub struct DistroAuditCell {
    pub distro: String,
    pub level: CompatLevel,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfigCompatAudit {
    pub id: String,
    pub name: String,
    pub display_server: String,
    pub declared_distros: Vec<String>,
    pub matrix: Vec<DistroAuditCell>,
    pub warnings: Vec<String>,
}

/// Audit a single configuration across all reference Linux distributions.
pub fn audit_config_matrix(
    id: &str,
    cfg: &ConfigData,
    pkg_map: Option<&PackageMap>,
) -> ConfigCompatAudit {
    let target_display = match cfg.display_server.as_str() {
        "x11" => "x11",
        _ => "wayland",
    };

    let mut matrix = Vec::with_capacity(MATRIX_DISTROS.len());
    let mut warnings = Vec::new();

    for &distro in MATRIX_DISTROS {
        let host = HostProfile::simulated(distro, target_display);
        let report = evaluate_full_config(&host, id, cfg, pkg_map);
        let claimed = cfg.distros.iter().any(|d| host.matches_distro(d));

        if claimed && report.level != CompatLevel::Compatible {
            if let Some(detail) = report.reasons.iter().find(|r| {
                r.contains("AUR") || r.contains("not in official") || r.contains("Requires")
            }) {
                warnings.push(format!(
                    "`{id}` declares compatibility with `{distro}`, but detected caveat: {detail}"
                ));
            }
        }

        matrix.push(DistroAuditCell {
            distro: distro.to_string(),
            level: report.level,
            notes: report.reasons,
        });
    }

    ConfigCompatAudit {
        id: id.to_string(),
        name: cfg.name.clone(),
        display_server: cfg.display_server.clone(),
        declared_distros: cfg.distros.clone(),
        matrix,
        warnings,
    }
}

/// Render a sticky GitHub PR Markdown report for the Compatibility Detector Bot.
pub fn render_compat_bot_markdown(audits: &[ConfigCompatAudit]) -> String {
    let mut out = String::new();
    out.push_str("<!-- zerotsoa-compat-bot -->\n");
    out.push_str("## 🤖 0xTsoa Compatibility Bot Report\n\n");

    if audits.is_empty() {
        out.push_str("No configuration JSON files were changed in this pull request.\n");
        return out;
    }

    out.push_str(
        "| Setup | Display | Arch | Fedora | Ubuntu | Debian | NixOS | Void |\n",
    );
    out.push_str(
        "| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n",
    );

    for audit in audits {
        let cell_badge = |distro: &str| -> &'static str {
            match audit.matrix.iter().find(|c| c.distro == distro).map(|c| c.level) {
                Some(CompatLevel::Compatible) => "✅",
                Some(CompatLevel::Partial) => "⚠️",
                Some(CompatLevel::Incompatible) => "❌",
                None => "—",
            }
        };
        out.push_str(&format!(
            "| `{}` ({}) | `{}` | {} | {} | {} | {} | {} | {} |\n",
            audit.id,
            audit.name.replace('|', "\\|"),
            audit.display_server,
            cell_badge("arch"),
            cell_badge("fedora"),
            cell_badge("ubuntu"),
            cell_badge("debian"),
            cell_badge("nixos"),
            cell_badge("void"),
        ));
    }

    out.push_str("\nLegend: ✅ Compatible · ⚠️ Partial (missing official packages or AUR-only steps) · ❌ Incompatible\n");

    let all_warnings: Vec<&String> = audits.iter().flat_map(|a| a.warnings.iter()).collect();
    if !all_warnings.is_empty() {
        out.push_str("\n### Detected Compatibility Notes\n");
        for w in all_warnings {
            out.push_str(&format!("- {w}\n"));
        }
    }

    out.push_str("\n<sub>Generated automatically by `zerotsoa registry compat-bot` using `registry/packages.json`.</sub>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{ApiV1Author, ApiV1Source};

    fn sample_entry(distros: &[&str], ds: &str, category: &str) -> ApiV1IndexEntry {
        ApiV1IndexEntry {
            id: "alice/test".to_string(),
            name: "Test Setup".to_string(),
            author: ApiV1Author {
                name: "alice".to_string(),
                github: "alice".to_string(),
                verified: true,
            },
            summary: "Test config".to_string(),
            license: "MIT".to_string(),
            category: category.to_string(),
            wm: "hyprland".to_string(),
            distros: distros.iter().map(|s| (*s).to_string()).collect(),
            theme_style: "nord".to_string(),
            display_server: ds.to_string(),
            tags: vec![],
            source: ApiV1Source {
                repo: "https://github.com/alice/test".to_string(),
                git_ref: "a".repeat(40),
            },
            version: None,
            updated_at: "2026-12-07".to_string(),
            tier: Some(1),
            difficulty: Some("easy".to_string()),
            install_reviewed: true,
            votes: 10,
            stars: 50,
            config_path: "/configs/alice/test/config.json".to_string(),
            config_sha256: "0".repeat(64),
        }
    }

    #[test]
    fn evaluates_distro_and_display_server_compatibility() {
        let ubuntu_wayland = HostProfile::simulated("ubuntu", "wayland");
        let arch_wayland = HostProfile::simulated("arch", "wayland");
        let eos_wayland = HostProfile::simulated("endeavouros", "wayland");

        let arch_dotfiles = sample_entry(&["arch"], "wayland", "dotfiles");
        assert_eq!(
            evaluate_index_entry(&arch_wayland, &arch_dotfiles).level,
            CompatLevel::Compatible
        );
        assert_eq!(
            evaluate_index_entry(&eos_wayland, &arch_dotfiles).level,
            CompatLevel::Compatible
        );
        assert_eq!(
            evaluate_index_entry(&ubuntu_wayland, &arch_dotfiles).level,
            CompatLevel::Incompatible
        );

        let nix_only = sample_entry(&["nixos"], "wayland", "dotfiles");
        assert_eq!(
            evaluate_index_entry(&arch_wayland, &nix_only).level,
            CompatLevel::Incompatible
        );

        let x11_any = sample_entry(&["any"], "x11", "dotfiles");
        assert_eq!(
            evaluate_index_entry(&ubuntu_wayland, &x11_any).level,
            CompatLevel::Partial
        );
    }

    #[test]
    fn compat_bot_audits_matrix_and_renders_markdown() {
        let cfg: ConfigData = serde_json::from_value(serde_json::json!({
            "name": "Hypr Starter",
            "author": { "name": "alice", "github": "alice" },
            "summary": "Beginner Hyprland dotfiles",
            "license": "MIT",
            "category": "dotfiles",
            "wm": "hyprland",
            "distros": ["any"],
            "themeStyle": "nord",
            "displayServer": "wayland",
            "tags": [],
            "source": {
                "repo": "https://github.com/alice/hypr-starter",
                "ref": "a".repeat(40),
                "readme": "README.md"
            },
            "updatedAt": "2026-12-08",
            "screenshots": [],
            "install": {
                "difficulty": "easy",
                "reviewed": true,
                "steps": [{
                    "id": "deps",
                    "title": "Install AUR helper package",
                    "commands": ["yay -S hyprpaper-git"]
                }]
            }
        }))
        .expect("valid test config");

        let audit = audit_config_matrix("alice/hypr-starter", &cfg, None);
        assert_eq!(audit.matrix.len(), MATRIX_DISTROS.len());
        let arch_cell = audit.matrix.iter().find(|c| c.distro == "arch").unwrap();
        let ubuntu_cell = audit.matrix.iter().find(|c| c.distro == "ubuntu").unwrap();
        assert_eq!(arch_cell.level, CompatLevel::Compatible);
        assert_eq!(ubuntu_cell.level, CompatLevel::Incompatible);
        assert!(!audit.warnings.is_empty());

        let md = render_compat_bot_markdown(&[audit]);
        assert!(md.contains("<!-- zerotsoa-compat-bot -->"));
        assert!(md.contains("`alice/hypr-starter`"));
        assert!(md.contains("Detected Compatibility Notes"));
    }
}
