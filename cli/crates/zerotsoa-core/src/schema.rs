use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

pub const SOURCE_HOSTS: &[&str] = &["github.com", "gitlab.com", "codeberg.org"];

pub const ALLOWED_IMAGE_HOSTS: &[&str] = &[
    "raw.githubusercontent.com",
    "user-images.githubusercontent.com",
    "private-user-images.githubusercontent.com",
    "github.com",
    "i.imgur.com",
    "i.redd.it",
    "codeberg.org",
    "gitlab.com",
];

pub const PROTECTED_HOME_PREFIXES: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".kube",
    ".pki",
    ".password-store",
    ".config/gh",
    ".config/0xtsoa",
    ".local/state/0xtsoa",
];

static SHA1_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{40}$").unwrap());
static TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(v?\d+(\.\d+)*([-+._][0-9A-Za-z.-]+)?|release-[0-9A-Za-z.-]+)$").unwrap()
});
static SLUG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]{2,47}$").unwrap());
static GITHUB_USER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$").unwrap());
static DATE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap());
static SHA256_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").unwrap());
static PKG_NAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9.+_:@/-]{0,79}$").unwrap());
static DEPLOY_BAD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[*?$`|;\\]").unwrap());

pub static SESSION_RELOAD_RES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"^hyprctl\s+reload\b",
        r"^swaymsg\s+reload\b",
        r"^i3-msg\s+(?:reload|restart)\b",
        r"^bspc\s+wm\s+-r\b",
        r"^awesome-client\b",
        r"^qdbus\b.*\breconfigure\b",
        r"^niri\s+msg\b",
        r"^herbstclient\s+reload\b",
        r"^qtile\s+cmd-obj\b.*\breload",
    ]
    .into_iter()
    .map(|p| Regex::new(p).unwrap())
    .collect()
});

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigData {
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub name: String,
    pub author: Author,
    #[serde(default = "default_lang")]
    pub lang: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub license: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub updated_at: String,
    pub distros: Vec<String>,
    #[serde(default = "default_category")]
    pub category: String,
    pub wm: String,
    #[serde(default = "default_theme_style")]
    pub theme_style: String,
    pub display_server: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub specs: BTreeMap<String, String>,
    pub screenshots: Vec<Screenshot>,
    pub source: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<Install>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deploy: Option<DeployConfig>,
    #[serde(default)]
    pub keybindings: Vec<Keybinding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
    #[serde(default)]
    pub example: bool,
}

fn default_lang() -> String {
    "en".to_string()
}
fn default_category() -> String {
    "dotfiles".to_string()
}
fn default_theme_style() -> String {
    "minimalist".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Author {
    pub name: String,
    pub github: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified: Option<Verified>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Verified {
    pub by: String,
    pub at: String,
    pub issue: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Screenshot {
    pub url: String,
    pub alt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Source {
    pub repo: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
    #[serde(default = "default_readme")]
    pub readme: String,
}

fn default_readme() -> String {
    "README.md".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Install {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<InstallScript>,
    #[serde(default)]
    pub steps: Vec<InstallStep>,
    #[serde(default)]
    pub packages: Vec<InstallPackageLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallScript {
    pub url: String,
    pub sha256: String,
    #[serde(default = "default_shell")]
    pub shell: String,
}

fn default_shell() -> String {
    "bash".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallStep {
    pub id: String,
    pub title: String,
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallPackageLink {
    #[serde(rename = "type")]
    pub pkg_type: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployConfig {
    #[serde(default = "default_strategy")]
    pub strategy: String,
    pub mappings: Vec<DeployMapping>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packages: Option<BTreeMap<String, Vec<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reload: Option<Vec<String>>,
}

fn default_strategy() -> String {
    "copy".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployMapping {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub executable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Keybinding {
    pub keys: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    #[serde(default)]
    pub install_reviewed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigId {
    pub id: String,
    pub author: String,
    pub slug: String,
}

pub fn is_valid_slug(slug: &str) -> bool {
    SLUG_RE.is_match(slug)
}

pub fn is_pinned_ref(git_ref: &str) -> bool {
    if matches!(
        git_ref,
        "main" | "master" | "dev" | "develop" | "HEAD" | "latest" | "trunk"
    ) {
        return false;
    }
    SHA1_RE.is_match(git_ref) || TAG_RE.is_match(git_ref)
}

pub fn is_sha1(git_ref: &str) -> bool {
    SHA1_RE.is_match(git_ref)
}

pub fn normalize_repo_url(url: &str) -> String {
    let trimmed = url
        .trim()
        .trim_matches(|c| c == '\'' || c == '"')
        .to_ascii_lowercase();
    let no_slash = trimmed.trim_end_matches('/');
    no_slash
        .strip_suffix(".git")
        .unwrap_or(no_slash)
        .trim_end_matches('/')
        .to_string()
}

pub fn is_protected_home_path(target: &str) -> bool {
    let Some(rest) = target.strip_prefix("~/") else {
        return false;
    };
    let rel = rest.trim_end_matches('/');
    PROTECTED_HOME_PREFIXES
        .iter()
        .any(|prefix| rel == *prefix || rel.starts_with(&format!("{prefix}/")))
}

pub fn is_safe_repo_relative_path(rel: &str) -> bool {
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('~') || DEPLOY_BAD_RE.is_match(rel)
    {
        return false;
    }
    !rel.split('/').any(|s| s == ".." || s == ".")
}

pub fn is_safe_home_target(target: &str) -> bool {
    let Some(rest) = target.strip_prefix("~/") else {
        return false;
    };
    if rest.is_empty() || DEPLOY_BAD_RE.is_match(target) {
        return false;
    }
    let trimmed = rest.trim_end_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    if trimmed
        .split('/')
        .any(|s| s.is_empty() || s == ".." || s == ".")
    {
        return false;
    }
    !is_protected_home_path(target)
}

pub fn id_from_path(path: &Path) -> Option<ConfigId> {
    let normalized = path.to_string_lossy().replace('\\', "/");
    let after = normalized
        .rsplit_once("/configs/")
        .map(|(_, rest)| rest)
        .or_else(|| normalized.strip_prefix("configs/"))?;
    let mut parts = after.split('/');
    let author = parts.next()?;
    let file = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let slug = file.strip_suffix(".json")?;
    Some(ConfigId {
        id: format!("{author}/{slug}"),
        author: author.to_string(),
        slug: slug.to_string(),
    })
}

pub fn is_allowed_image_url(url: &str) -> bool {
    if url.starts_with('/') || url.starts_with("./") {
        return true;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    ALLOWED_IMAGE_HOSTS.contains(&host)
}

/// Pure-Rust structural validator mirroring `src/lib/schema.ts` constraints.
pub fn validate_config(data: &ConfigData, expected_author: Option<&str>) -> Vec<String> {
    let mut errors = Vec::new();

    if data.name.len() < 3 || data.name.len() > 80 {
        errors.push("name must be 3–80 chars".to_string());
    }
    if !GITHUB_USER_RE.is_match(&data.author.github) {
        errors.push(format!("invalid author.github '{}'", data.author.github));
    }
    if let Some(folder_author) = expected_author {
        if !folder_author.eq_ignore_ascii_case(&data.author.github) {
            errors.push(format!(
                "folder author '{folder_author}' does not match author.github '{}'",
                data.author.github
            ));
        }
    }
    if data.summary.len() < 10 || data.summary.len() > 200 {
        errors.push("summary must be 10–200 chars".to_string());
    }
    if !DATE_RE.is_match(&data.updated_at) {
        errors.push("updatedAt must be YYYY-MM-DD".to_string());
    }
    if data.distros.is_empty() || data.distros.len() > 8 {
        errors.push("distros must have 1–8 entries".to_string());
    }
    if data.screenshots.is_empty() || data.screenshots.len() > 8 {
        errors.push("screenshots must have 1–8 entries".to_string());
    }
    for shot in &data.screenshots {
        if !is_allowed_image_url(&shot.url) {
            errors.push(format!("disallowed screenshot host: {}", shot.url));
        }
    }
    let repo_host = data
        .source
        .repo
        .strip_prefix("https://")
        .and_then(|r| r.split('/').next())
        .unwrap_or("");
    if !SOURCE_HOSTS.contains(&repo_host) {
        errors.push(format!(
            "source.repo must be on {}",
            SOURCE_HOSTS.join(", ")
        ));
    }
    if !is_pinned_ref(&data.source.git_ref) {
        errors.push(format!(
            "source.ref '{}' must be a 40-char SHA or version tag",
            data.source.git_ref
        ));
    }
    if data.source.readme.contains("..") {
        errors.push("source.readme must not contain '..'".to_string());
    }

    let has_steps = data
        .install
        .as_ref()
        .is_some_and(|i| !i.steps.is_empty());
    let has_deploy = data
        .deploy
        .as_ref()
        .is_some_and(|d| !d.mappings.is_empty());

    if data.category != "resource" && !has_steps && !has_deploy {
        errors.push("non-resource entry must provide install.steps or deploy".to_string());
    }

    if let Some(install) = &data.install {
        if let Some(script) = &install.script {
            if !SHA256_RE.is_match(&script.sha256) {
                errors.push("install.script.sha256 must be 64 lowercase hex chars".to_string());
            }
        }
        let mut seen_ids = HashSet::new();
        for step in &install.steps {
            if !seen_ids.insert(step.id.as_str()) {
                errors.push(format!("duplicate install step id '{}'", step.id));
            }
        }
    }

    if let Some(deploy) = &data.deploy {
        if deploy.strategy != "copy" && deploy.strategy != "symlink" {
            errors.push(format!("invalid deploy.strategy '{}'", deploy.strategy));
        }
        if deploy.mappings.is_empty() || deploy.mappings.len() > 100 {
            errors.push("deploy.mappings must have 1–100 items".to_string());
        }
        for m in &deploy.mappings {
            if !is_safe_repo_relative_path(&m.from) {
                errors.push(format!("unsafe deploy.mappings[].from '{}'", m.from));
            }
            if !is_safe_home_target(&m.to) {
                errors.push(format!("unsafe or protected deploy.mappings[].to '{}'", m.to));
            }
        }
        if let Some(pkgs) = &deploy.packages {
            for (distro, list) in pkgs {
                for pkg in list {
                    if !PKG_NAME_RE.is_match(pkg) {
                        errors.push(format!("invalid package name '{pkg}' in deploy.packages.{distro}"));
                    }
                }
            }
        }
        if let Some(reloads) = &deploy.reload {
            for cmd in reloads {
                if !SESSION_RELOAD_RES.iter().any(|re| re.is_match(cmd)) {
                    errors.push(format!("unrecognized deploy.reload command '{cmd}'"));
                }
            }
        }
    }

    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_pinned_refs_and_protected_paths() {
        assert!(is_pinned_ref("a".repeat(40).as_str()));
        assert!(is_pinned_ref("v1.2.3"));
        assert!(!is_pinned_ref("main"));
        assert!(!is_pinned_ref("latest"));

        assert!(is_protected_home_path("~/.ssh/config"));
        assert!(is_protected_home_path("~/.config/0xtsoa/credentials.toml"));
        assert!(!is_protected_home_path("~/.config/hypr/hyprland.conf"));
        assert!(is_safe_home_target("~/.config/hypr"));
        assert!(!is_safe_home_target("~/.config/../etc/passwd"));
        assert!(!is_safe_home_target("~/.ssh/id_ed25519"));
    }
}
