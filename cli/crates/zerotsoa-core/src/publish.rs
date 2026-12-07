use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use thiserror::Error;

use crate::schema::{
    Author, ConfigData, DeployConfig, DeployMapping, SOURCE_HOSTS, Screenshot, Source,
    is_allowed_image_url, is_pinned_ref, is_sha1, is_valid_slug,
};

static MD_IMG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"!\[([^\]]*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)"#).unwrap());
static HTML_IMG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<img\b[^>]*\bsrc=["']([^"']+)["'][^>]*>"#).unwrap());
static SEMVER_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^v?\d+(?:\.\d+)*$").unwrap());

#[derive(Debug, Error)]
pub enum PublishError {
    #[error("not a git repository (no .git found in '{0}' or ancestors)")]
    NotAGitRepo(PathBuf),
    #[error("cannot resolve HEAD commit SHA in '{0}'")]
    UnresolvedHead(PathBuf),
    #[error("no supported remote origin URL found (supported: github.com, gitlab.com, codeberg.org)")]
    MissingRemote,
    #[error("invalid slug '{0}': must match ^[a-z0-9][a-z0-9-]{{2,47}}$")]
    InvalidSlug(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone)]
pub struct DiscoveredRepo {
    pub repo_root: PathBuf,
    pub repo_url: String,
    pub owner: String,
    pub repo_name: String,
    pub head_sha: String,
    pub version_tag: Option<String>,
    pub license: String,
    pub wm: String,
    pub display_server: String,
    pub category: String,
    pub specs: BTreeMap<String, String>,
    pub tags: Vec<String>,
    pub screenshots: Vec<Screenshot>,
    pub mappings: Vec<DeployMapping>,
    pub reload: Vec<String>,
    pub readme_path: String,
}

/// Normalize SSH/HTTPS forge remote URLs into canonical `https://<host>/<owner>/<repo>`.
pub fn normalize_remote_url(raw: &str) -> Option<(String, String, String)> {
    let trimmed = raw.trim().trim_end_matches('/');
    let https = if let Some(rest) = trimmed.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        format!("https://{host}/{path}")
    } else if let Some(rest) = trimmed.strip_prefix("ssh://git@") {
        format!("https://{rest}")
    } else if trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        return None;
    };

    let no_git = https.strip_suffix(".git").unwrap_or(&https).trim_end_matches('/');
    let rest = no_git.strip_prefix("https://")?;
    let mut parts = rest.split('/').filter(|s| !s.is_empty());
    let host = parts.next()?;
    if !SOURCE_HOSTS.contains(&host) {
        return None;
    }
    let owner = parts.next()?.to_string();
    let repo_name = parts.next_back()?.to_string();
    Some((no_git.to_string(), owner, repo_name))
}

fn find_git_dir(start: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut cur = fs::canonicalize(start).ok()?;
    loop {
        let dot_git = cur.join(".git");
        if dot_git.is_dir() {
            return Some((cur, dot_git));
        }
        if dot_git.is_file() {
            let content = fs::read_to_string(&dot_git).ok()?;
            if let Some(target) = content.trim().strip_prefix("gitdir:") {
                let target_path = PathBuf::from(target.trim());
                let resolved = if target_path.is_absolute() {
                    target_path
                } else {
                    cur.join(target_path)
                };
                return Some((cur, resolved));
            }
        }
        if !cur.pop() {
            return None;
        }
    }
}

fn read_packed_refs(git_dir: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(content) = fs::read_to_string(git_dir.join("packed-refs")) else {
        return map;
    };
    let mut last_ref: Option<String> = None;
    for line in content.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(peeled) = t.strip_prefix('^') {
            if let Some(ref r) = last_ref {
                if is_sha1(peeled) {
                    map.insert(r.clone(), peeled.to_ascii_lowercase());
                }
            }
            continue;
        }
        if let Some((sha, name)) = t.split_once(' ') {
            if is_sha1(sha) {
                let name = name.trim().to_string();
                map.insert(name.clone(), sha.to_ascii_lowercase());
                last_ref = Some(name);
            }
        }
    }
    map
}

fn resolve_head_sha(git_dir: &Path) -> Option<String> {
    let head_raw = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head_raw.trim();
    if is_sha1(head) {
        return Some(head.to_ascii_lowercase());
    }
    let ref_name = head.strip_prefix("ref:")?.trim();
    let loose = git_dir.join(ref_name);
    if let Ok(sha) = fs::read_to_string(&loose) {
        let s = sha.trim().to_ascii_lowercase();
        if is_sha1(&s) {
            return Some(s);
        }
    }
    read_packed_refs(git_dir).get(ref_name).cloned()
}

fn resolve_matching_version_tag(git_dir: &Path, head_sha: &str) -> Option<String> {
    let mut tags: Vec<String> = Vec::new();

    for (ref_name, sha) in read_packed_refs(git_dir) {
        if let Some(tag) = ref_name.strip_prefix("refs/tags/") {
            if sha.eq_ignore_ascii_case(head_sha) && SEMVER_TAG_RE.is_match(tag) {
                tags.push(tag.to_string());
            }
        }
    }

    let tags_dir = git_dir.join("refs/tags");
    if tags_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&tags_dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if !SEMVER_TAG_RE.is_match(&name) {
                    continue;
                }
                if let Ok(sha) = fs::read_to_string(e.path()) {
                    if sha.trim().eq_ignore_ascii_case(head_sha) && !tags.contains(&name) {
                        tags.push(name);
                    }
                }
            }
        }
    }

    tags.sort();
    tags.pop()
}

fn read_origin_url(git_dir: &Path) -> Option<String> {
    let config = fs::read_to_string(git_dir.join("config")).ok()?;
    let mut in_origin = false;
    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_origin = trimmed == r#"[remote "origin"]"#;
            continue;
        }
        if in_origin {
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == "url" {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

fn detect_license(root: &Path) -> String {
    for candidate in ["LICENSE", "LICENSE.md", "LICENSE.txt", "COPYING"] {
        let Ok(text) = fs::read_to_string(root.join(candidate)) else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        if lower.contains("permission is hereby granted, free of charge") {
            return "MIT".to_string();
        }
        if lower.contains("gnu general public license") && lower.contains("version 3") {
            return "GPL-3.0-only".to_string();
        }
        if lower.contains("gnu general public license") && lower.contains("version 2") {
            return "GPL-2.0-only".to_string();
        }
        if lower.contains("apache license") && lower.contains("version 2.0") {
            return "Apache-2.0".to_string();
        }
        if lower.contains("mozilla public license") && lower.contains("2.0") {
            return "MPL-2.0".to_string();
        }
        if lower.contains("redistribution and use in source and binary forms") {
            return "BSD-3-Clause".to_string();
        }
        if lower.contains("cc0 1.0 universal") {
            return "CC0-1.0".to_string();
        }
    }
    "MIT".to_string()
}

/// Build pinned raw image URL for a repo-relative asset path.
pub fn raw_file_url(repo_url: &str, git_ref: &str, rel_path: &str) -> String {
    let clean = rel_path.trim_start_matches("./").trim_start_matches('/');
    let trimmed = repo_url.trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
        return format!("https://raw.githubusercontent.com/{rest}/{git_ref}/{clean}");
    }
    if trimmed.starts_with("https://gitlab.com/") {
        return format!("{trimmed}/-/raw/{git_ref}/{clean}");
    }
    if trimmed.starts_with("https://codeberg.org/") {
        let kind = if is_sha1(git_ref) { "commit" } else { "tag" };
        return format!("{trimmed}/raw/{kind}/{git_ref}/{clean}");
    }
    format!("{trimmed}/{clean}")
}

fn extract_readme_screenshots(
    root: &Path,
    readme_rel: &str,
    repo_url: &str,
    head_sha: &str,
    project_name: &str,
) -> Vec<Screenshot> {
    let Ok(readme) = fs::read_to_string(root.join(readme_rel)) else {
        return Vec::new();
    };

    let mut shots: Vec<Screenshot> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    let mut consider = |raw_url: &str, alt: &str| {
        if shots.len() >= 8 {
            return;
        }
        let u = raw_url.trim();
        // Skip badges and shields
        if u.contains("shields.io") || u.contains("badge") || u.ends_with(".svg") {
            return;
        }
        let resolved = if u.starts_with("https://") {
            if !is_allowed_image_url(u) {
                return;
            }
            u.to_string()
        } else if !u.starts_with("http://") && !u.starts_with('#') && !u.starts_with("data:") {
            let rel = u.trim_start_matches("./").trim_start_matches('/');
            if !root.join(rel).is_file() {
                return;
            }
            raw_file_url(repo_url, head_sha, rel)
        } else {
            return;
        };

        if seen.contains(&resolved) {
            return;
        }
        seen.push(resolved.clone());
        let alt_text = if alt.trim().len() >= 5 {
            alt.trim().chars().take(200).collect()
        } else {
            format!("Screenshot {} of {project_name}", shots.len() + 1)
        };
        shots.push(Screenshot {
            url: resolved,
            alt: alt_text,
            caption: None,
        });
    };

    for caps in MD_IMG_RE.captures_iter(&readme) {
        consider(&caps[2], &caps[1]);
    }
    for caps in HTML_IMG_RE.captures_iter(&readme) {
        consider(&caps[1], "");
    }
    shots
}

fn find_component_dir(root: &Path, names: &[&str]) -> Option<String> {
    let prefixes = [".config", "config", "dots", ""];
    for prefix in prefixes {
        for name in names {
            let rel = if prefix.is_empty() {
                (*name).to_string()
            } else {
                format!("{prefix}/{name}")
            };
            if root.join(&rel).is_dir() {
                return Some(rel);
            }
        }
    }
    None
}

/// Inspect a local dotfiles Git repository in pure Rust (zero `git` binary dependency)
/// and infer metadata, screenshots, stack specs, and Schema v1.1 `deploy.mappings`.
pub fn discover_repo(path: &Path, repo_override: Option<&str>) -> Result<DiscoveredRepo, PublishError> {
    let (repo_root, git_dir) =
        find_git_dir(path).ok_or_else(|| PublishError::NotAGitRepo(path.to_path_buf()))?;
    let head_sha =
        resolve_head_sha(&git_dir).ok_or_else(|| PublishError::UnresolvedHead(repo_root.clone()))?;
    let version_tag = resolve_matching_version_tag(&git_dir, &head_sha);

    let raw_remote = repo_override
        .map(ToString::to_string)
        .or_else(|| read_origin_url(&git_dir))
        .ok_or(PublishError::MissingRemote)?;
    let (repo_url, owner, repo_name) =
        normalize_remote_url(&raw_remote).ok_or(PublishError::MissingRemote)?;

    let license = detect_license(&repo_root);
    let readme_path = ["README.md", "readme.md", "Readme.md"]
        .into_iter()
        .find(|p| repo_root.join(p).is_file())
        .unwrap_or("README.md")
        .to_string();

    let mut wm = "any".to_string();
    let mut display_server = "wayland".to_string();
    let mut specs = BTreeMap::new();
    let mut tags: Vec<String> = Vec::new();
    let mut mappings: Vec<DeployMapping> = Vec::new();
    let mut reload: Vec<String> = Vec::new();

    let wm_candidates = [
        ("hypr", "hyprland", "wayland", Some("hyprctl reload")),
        ("sway", "sway", "wayland", Some("swaymsg reload")),
        ("niri", "niri", "wayland", None),
        ("river", "river", "wayland", None),
        ("i3", "i3", "x11", Some("i3-msg restart")),
        ("bspwm", "bspwm", "x11", Some("bspc wm -r")),
        ("awesome", "awesome", "x11", Some("awesome-client 'awesome.restart()'")),
        ("qtile", "qtile", "both", None),
    ];

    for (dir_name, wm_key, ds, reload_cmd) in wm_candidates {
        if let Some(rel) = find_component_dir(&repo_root, &[dir_name]) {
            if wm == "any" {
                wm = wm_key.to_string();
                display_server = ds.to_string();
                if let Some(rc) = reload_cmd {
                    reload.push(rc.to_string());
                }
            }
            mappings.push(DeployMapping {
                from: rel,
                to: format!("~/.config/{dir_name}"),
                executable: false,
            });
        }
    }

    let components: &[(&str, &str, &str, &str)] = &[
        ("waybar", "bar", "Waybar", "waybar"),
        ("polybar", "bar", "Polybar", "polybar"),
        ("eww", "bar", "Eww", "eww"),
        ("quickshell", "bar", "Quickshell", "quickshell"),
        ("ags", "bar", "AGS", "ags"),
        ("kitty", "terminal", "Kitty", "kitty"),
        ("alacritty", "terminal", "Alacritty", "alacritty"),
        ("foot", "terminal", "Foot", "foot"),
        ("wezterm", "terminal", "WezTerm", "wezterm"),
        ("ghostty", "terminal", "Ghostty", "ghostty"),
        ("rofi", "launcher", "Rofi", "rofi"),
        ("fuzzel", "launcher", "Fuzzel", "fuzzel"),
        ("wofi", "launcher", "Wofi", "wofi"),
        ("walker", "launcher", "Walker", "walker"),
        ("dunst", "notifications", "Dunst", "dunst"),
        ("mako", "notifications", "Mako", "mako"),
        ("swaync", "notifications", "SwayNC", "swaync"),
        ("nvim", "editor", "Neovim", "neovim"),
        ("fish", "shell", "Fish", "fish"),
    ];

    for &(dir_name, spec_key, label, tag) in components {
        if let Some(rel) = find_component_dir(&repo_root, &[dir_name]) {
            specs
                .entry(spec_key.to_string())
                .or_insert_with(|| label.to_string());
            if tags.len() < 10 && !tags.iter().any(|t| t == tag) {
                tags.push(tag.to_string());
            }
            mappings.push(DeployMapping {
                from: rel,
                to: format!("~/.config/{dir_name}"),
                executable: false,
            });
        }
    }

    let screenshots =
        extract_readme_screenshots(&repo_root, &readme_path, &repo_url, &head_sha, &repo_name);

    Ok(DiscoveredRepo {
        repo_root,
        repo_url,
        owner,
        repo_name,
        head_sha,
        version_tag,
        license,
        wm,
        display_server,
        category: "dotfiles".to_string(),
        specs,
        tags,
        screenshots,
        mappings,
        reload,
        readme_path,
    })
}

pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').chars().take(48).collect()
}

/// Build a schema-valid `ConfigData` draft from a `DiscoveredRepo`.
pub fn build_config_draft(
    repo: &DiscoveredRepo,
    name: Option<String>,
    summary: Option<String>,
    distros: Vec<String>,
    theme_style: String,
    today: &str,
) -> Result<(String, ConfigData), PublishError> {
    let slug = slugify(&repo.repo_name);
    if !is_valid_slug(&slug) {
        return Err(PublishError::InvalidSlug(slug));
    }
    let display_name = name.unwrap_or_else(|| repo.repo_name.clone());
    let summary_text = summary.unwrap_or_else(|| {
        format!(
            "Reproducible {} dotfiles by @{} managed with zerotsoa.",
            repo.wm, repo.owner
        )
    });

    let screenshots = if repo.screenshots.is_empty() {
        vec![Screenshot {
            url: "/screenshots/fallback-terminal.svg".to_string(),
            alt: format!("Preview placeholder for {display_name}"),
            caption: None,
        }]
    } else {
        repo.screenshots.clone()
    };

    let deploy = if repo.mappings.is_empty() {
        None
    } else {
        Some(DeployConfig {
            strategy: "copy".to_string(),
            mappings: repo.mappings.clone(),
            packages: None,
            reload: if repo.reload.is_empty() {
                None
            } else {
                Some(repo.reload.clone())
            },
        })
    };

    let cfg = ConfigData {
        schema: Some("../../schema/config.schema.json".to_string()),
        name: display_name,
        author: Author {
            name: repo.owner.clone(),
            github: repo.owner.clone(),
            verified: None,
        },
        lang: "en".to_string(),
        summary: summary_text,
        description: None,
        license: repo.license.clone(),
        version: repo.version_tag.clone(),
        updated_at: today.to_string(),
        distros: if distros.is_empty() {
            vec!["arch".to_string()]
        } else {
            distros
        },
        category: repo.category.clone(),
        wm: repo.wm.clone(),
        theme_style,
        display_server: repo.display_server.clone(),
        tags: repo.tags.clone(),
        specs: repo.specs.clone(),
        screenshots,
        source: Source {
            repo: repo.repo_url.clone(),
            git_ref: repo.head_sha.clone(),
            readme: repo.readme_path.clone(),
        },
        install: None,
        deploy,
        keybindings: vec![],
        review: None,
        example: false,
    };

    Ok((slug, cfg))
}

/// Update an existing `.0xtsoa.json` manifest's `source.ref` and `version` to current `HEAD`.
pub fn bump_manifest(manifest_path: &Path, repo: &DiscoveredRepo) -> Result<ConfigData, PublishError> {
    let raw = fs::read_to_string(manifest_path)?;
    let mut cfg: ConfigData = serde_json::from_str(&raw)?;
    if is_pinned_ref(&repo.head_sha) {
        cfg.source.git_ref = repo.head_sha.clone();
    }
    cfg.version = repo.version_tag.clone();
    // Never allow client-side forgery of protected fields
    cfg.author.verified = None;
    cfg.review = None;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::validate_config;
    use tempfile::TempDir;

    #[test]
    fn normalizes_ssh_and_https_remotes() {
        assert_eq!(
            normalize_remote_url("git@github.com:alice/hypr-dots.git"),
            Some((
                "https://github.com/alice/hypr-dots".to_string(),
                "alice".to_string(),
                "hypr-dots".to_string()
            ))
        );
        assert_eq!(
            normalize_remote_url("https://codeberg.org/bob/sway-rice.git"),
            Some((
                "https://codeberg.org/bob/sway-rice".to_string(),
                "bob".to_string(),
                "sway-rice".to_string()
            ))
        );
        assert!(normalize_remote_url("https://example.com/foo/bar").is_none());
    }

    #[test]
    fn discovers_local_dotfiles_repo_and_builds_valid_schema_v1_1_config() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let sha = "1234567890abcdef1234567890abcdef12345678";

        fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
        fs::create_dir_all(root.join(".git/refs/tags")).unwrap();
        fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(root.join(".git/refs/heads/main"), format!("{sha}\n")).unwrap();
        fs::write(root.join(".git/refs/tags/v1.4.0"), format!("{sha}\n")).unwrap();
        fs::write(
            root.join(".git/config"),
            "[remote \"origin\"]\n\turl = git@github.com:alice/hypr-dots.git\n",
        )
        .unwrap();

        fs::create_dir_all(root.join(".config/hypr")).unwrap();
        fs::create_dir_all(root.join(".config/waybar")).unwrap();
        fs::create_dir_all(root.join(".config/kitty")).unwrap();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join(".config/hypr/hyprland.conf"), "monitor=,\n").unwrap();
        fs::write(root.join("assets/preview.png"), b"fakepng").unwrap();
        fs::write(
            root.join("LICENSE"),
            "MIT License\nPermission is hereby granted, free of charge...",
        )
        .unwrap();
        fs::write(
            root.join("README.md"),
            "# Hypr Dots\n![Hyprland desktop preview](./assets/preview.png)\n",
        )
        .unwrap();

        let discovered = discover_repo(root, None).unwrap();
        assert_eq!(discovered.owner, "alice");
        assert_eq!(discovered.head_sha, sha);
        assert_eq!(discovered.version_tag.as_deref(), Some("v1.4.0"));
        assert_eq!(discovered.license, "MIT");
        assert_eq!(discovered.wm, "hyprland");
        assert_eq!(discovered.display_server, "wayland");
        assert_eq!(discovered.specs.get("bar").map(String::as_str), Some("Waybar"));
        assert_eq!(discovered.specs.get("terminal").map(String::as_str), Some("Kitty"));
        assert_eq!(
            discovered.screenshots[0].url,
            format!("https://raw.githubusercontent.com/alice/hypr-dots/{sha}/assets/preview.png")
        );

        let (slug, cfg) = build_config_draft(
            &discovered,
            Some("Alice Hypr Dots".to_string()),
            None,
            vec!["arch".to_string(), "fedora".to_string()],
            "catppuccin".to_string(),
            "2026-12-07",
        )
        .unwrap();
        assert_eq!(slug, "hypr-dots");
        let errors = validate_config(&cfg, Some("alice"));
        assert!(errors.is_empty(), "Unexpected validation errors: {errors:?}");
    }
}
