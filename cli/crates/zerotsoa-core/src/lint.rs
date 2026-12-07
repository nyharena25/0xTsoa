use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::commands::{InstallAction, classify_command};
use crate::schema::ConfigData;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LintSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LintIssue {
    pub rule: &'static str,
    pub severity: LintSeverity,
    pub step: String,
    pub command: String,
    pub message: &'static str,
}

const PIPE_TARGETS: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "fish", "python", "python3", "perl", "ruby", "node",
];

const INTERACTIVE: &[&str] = &[
    "nvim", "vim", "vi", "nano", "emacs", "micro", "less", "more", "man", "htop", "btop", "top",
    "nmtui", "ranger", "lf", "yazi", "mc",
];

const ARCH_FAMILY: &[&str] = &["arch", "endeavouros", "manjaro"];

static PIPE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:curl|wget)\b[^|;]*\|\s*(?:sudo\s+)?([\w.]+)").unwrap());
static SUBSHELL_FETCH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\$\(|<\(|`)\s*(?:curl|wget)\b").unwrap());
static CURL_WGET_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:curl|wget)\b").unwrap());
static URL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").unwrap());
static PINNED_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{ref\}\}|[0-9a-f]{40}|/releases/download/|/v?\d+\.\d[\w.-]*/").unwrap()
});
static DESTRUCTIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[;&|]\s*|sudo\s+)rm\s+(?:-\w*[rRf]|--recursive|--force)|(?:^|[;&|]\s*|sudo\s+)(?:dd|mkfs(?:\.\w+)?|wipefs|shred|fdisk|parted|sgdisk)\b|\bchown\s+-R\b|\bchmod\s+(?:-R\s+)?0?777\b").unwrap()
});
static ROOT_SHELL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bsudo\s+(?:-[^\WsiE]*[siE]|su\b|(?:ba|z)?sh\b)|^su\b").unwrap());
static SUDO_HOME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bsudo\s+(?:cp|mv|ln|mkdir|install|tee|rsync|chmod|git)\b[^;&|]*(?:~|\$HOME)")
        .unwrap()
});
static HARDCODED_HOME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:^|[\s"'=:])/(?:home/[A-Za-z_][\w.-]*|root)/"#).unwrap());
static BOOT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bgrub2?-(?:mkconfig|install)\b|\bupdate-grub2?\b|\bgrubby\b|\b(?:mkinitcpio|dracut|update-initramfs)\b|\b(?:bootctl|efibootmgr|kernelstub)\b|plymouth-set-default-theme\b.*\s-R\b").unwrap()
});
static SYSTEM_UPGRADE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:pacman|yay|paru)\s+-S\w*y|^(?:yay|paru)\s*$|\bapt(?:-get)?\s+(?:full-|dist-)?upgrade\b|\bdnf\s+(?:upgrade|update|distro-sync)\b|\bzypper\s+(?:up|update|dup|dist-upgrade)\b|\bxbps-install\s+-\w*u|\bapk\s+upgrade\b").unwrap()
});
static SECURITY_OFF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bsetenforce\s+0\b|\bufw\s+disable\b|/etc/sudoers|NOPASSWD|SigLevel\s*=\s*Never|\bsystemctl\s+(?:stop|disable|mask)\s+(?:--now\s+)?(?:firewalld|ufw|apparmor|auditd)\b|\bchmod\s+(?:[ugoa]*\+\w*s|[2-7][0-7]{3})\b|--nogpgcheck|--no-gpg-checks|--allow-unauthenticated|--skippgpcheck|--insecure\b|\bcurl\b.*\s-k\b|\bapt-key\s+add\b").unwrap()
});
static SYSTEM_PIP_NPM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bsudo\s+(?:-H\s+)?pip3?\s+install\b|--break-system-packages|\bsudo\s+npm\s+(?:i|install)\b").unwrap()
});
static DISPLAY_MANAGER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bsystemctl\s+enable\s+(?:--now\s+|-f\s+)*(?:sddm|gdm|lightdm|lxdm|ly|greetd)\b")
        .unwrap()
});
static SERVICES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bsystemctl\s+(?:--user\s+)?(?:enable|disable|mask)\b|\bchsh\b").unwrap()
});
static CARGO_INSTALL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bcargo\s+install\b").unwrap());
static CARGO_PIN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"--path\b|--locked\b|--version\b").unwrap());
static GO_LATEST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bgo\s+install\s+\S+@latest\b").unwrap());
static CLONE_CMD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bgit\s+clone\s+(\S.*)$").unwrap());
static CHECKOUT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bgit\s+-C\s+(\S+)\s+checkout\s+(\S+)").unwrap());
static PIN_SHA_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{40}$").unwrap());
static PIN_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^v?\d+(?:\.\d+)+(?:[-+][\w.]+)?$").unwrap());
static TEE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\btee\s+(\S+)").unwrap());

fn is_pin(r: &str) -> bool {
    r == "{{ref}}" || PIN_SHA_RE.is_match(r) || PIN_TAG_RE.is_match(r)
}

fn pipes_download_into_shell(cmd: &str) -> bool {
    PIPE_RE
        .captures(cmd)
        .is_some_and(|c| PIPE_TARGETS.contains(&&c[1]))
}

fn has_overwrite_redirect(cmd: &str) -> bool {
    // Check `tee <target>` without `-a`
    if let Some(caps) = TEE_RE.captures(cmd) {
        let arg = &caps[1];
        if arg != "-a"
            && (arg.starts_with('~')
                || arg.starts_with("$HOME")
                || arg.starts_with("\"$HOME")
                || arg.starts_with('/'))
        {
            return true;
        }
    }
    // Scan single `>` redirection (not `>>`, not fd `2>`, `&>`) targeting ~, $HOME, or / (except /dev/null)
    let bytes = cmd.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b != b'>' {
            continue;
        }
        let prev = i.checked_sub(1).map(|p| bytes[p]);
        let next = bytes.get(i + 1).copied();
        if next == Some(b'>') {
            continue;
        }
        if matches!(prev, Some(b'0'..=b'9' | b'&' | b'>')) {
            continue;
        }
        let target = cmd[i + 1..].trim_start();
        if target.starts_with('~')
            || target.starts_with("$HOME")
            || target.starts_with("\"$HOME")
            || (target.starts_with('/') && !target.starts_with("/dev/null"))
        {
            return true;
        }
    }
    false
}

fn is_interactive_cmd(cmd: &str) -> bool {
    let unsudo = cmd.strip_prefix("sudo ").unwrap_or(cmd).trim_start();
    let words: Vec<&str> = unsudo.split_whitespace().collect();
    let Some(first) = words.first() else {
        return false;
    };
    INTERACTIVE.contains(first) && !words.iter().any(|w| *w == "--headless" || *w == "--batch")
}

struct ParsedClone {
    dest: String,
    branch: Option<String>,
}

fn parse_clone(cmd: &str) -> Option<ParsedClone> {
    let caps = CLONE_CMD_RE.captures(cmd)?;
    let first_part = caps[1].split("&&").next().unwrap_or("");
    let words: Vec<&str> = first_part.split_whitespace().collect();
    let mut branch = None;
    let mut operands = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        if w == "--branch" || w == "-b" {
            if let Some(b) = words.get(i + 1) {
                branch = Some((*b).to_string());
                i += 2;
                continue;
            }
        } else if let Some(b) = w.strip_prefix("--branch=") {
            branch = Some(b.to_string());
        } else if !w.starts_with('-') {
            operands.push(w);
        }
        i += 1;
    }
    let repo = *operands.first()?;
    let dest = operands
        .get(1)
        .copied()
        .unwrap_or_else(|| {
            let trimmed = repo.trim_end_matches('/');
            let last = trimmed.rsplit('/').next().unwrap_or(trimmed);
            last.strip_suffix(".git").unwrap_or(last)
        })
        .trim_end_matches('/')
        .to_string();
    Some(ParsedClone { dest, branch })
}

fn clone_pinned(clone: &ParsedClone, later: &[(&str, &str)]) -> bool {
    if clone.branch.as_deref().is_some_and(is_pin) {
        return true;
    }
    later.iter().any(|(_, cmd)| {
        CHECKOUT_RE.captures(cmd).is_some_and(|c| {
            c[1].trim_end_matches('/') == clone.dest && is_pin(&c[2])
        })
    })
}

/// Evaluates all 13 hard lint rules and 6 warnings from `docs/INSTALL-STANDARD.md`.
pub fn lint_install_steps(data: &ConfigData) -> Vec<LintIssue> {
    let mut lines: Vec<(&str, &str)> = Vec::new();
    if let Some(install) = &data.install {
        for step in &install.steps {
            for cmd in &step.commands {
                lines.push((step.id.as_str(), cmd.trim()));
            }
        }
    }

    let mut issues = Vec::new();

    for (idx, &(step, cmd)) in lines.iter().enumerate() {
        if cmd.is_empty() || cmd.starts_with('#') {
            continue;
        }
        let actions = classify_command(cmd, &data.source);
        if actions.iter().all(|a| matches!(a, InstallAction::Note { .. })) {
            continue;
        }

        let push = |issues: &mut Vec<LintIssue>, rule: &'static str, severity: LintSeverity, message: &'static str| {
            issues.push(LintIssue {
                rule,
                severity,
                step: step.to_string(),
                command: cmd.to_string(),
                message,
            });
        };

        if pipes_download_into_shell(cmd) || SUBSHELL_FETCH_RE.is_match(cmd) {
            push(&mut issues, "remote-exec", LintSeverity::Error, "Runs downloaded code without checking it.");
        }
        if CURL_WGET_RE.is_match(cmd)
            && URL_RE
                .find_iter(cmd)
                .any(|m| !PINNED_URL_RE.is_match(m.as_str()))
        {
            push(&mut issues, "unpinned-download", LintSeverity::Error, "Downloads from a URL that can change.");
        }
        if DESTRUCTIVE_RE.is_match(cmd) {
            push(&mut issues, "destructive", LintSeverity::Error, "Deletes or rewrites data the installer cannot back up.");
        }
        if has_overwrite_redirect(cmd) {
            push(&mut issues, "overwrite-redirect", LintSeverity::Error, "Overwrites a file without a backup.");
        }
        if ROOT_SHELL_RE.is_match(cmd) {
            push(&mut issues, "root-shell", LintSeverity::Error, "Opens a root shell or keeps the user environment under sudo.");
        }
        if SUDO_HOME_RE.is_match(cmd) {
            push(&mut issues, "sudo-home", LintSeverity::Error, "Writes into the home folder as root.");
        }
        if HARDCODED_HOME_RE.is_match(cmd) {
            push(&mut issues, "hardcoded-home", LintSeverity::Error, "Uses a fixed home folder. Write ~/ instead.");
        }
        if is_interactive_cmd(cmd) {
            push(&mut issues, "interactive", LintSeverity::Error, "Opens an interactive program in the middle of the install.");
        }
        if BOOT_RE.is_match(cmd) {
            push(&mut issues, "boot-config", LintSeverity::Error, "Changes the bootloader or initramfs.");
        }
        if SYSTEM_UPGRADE_RE.is_match(cmd) {
            push(&mut issues, "system-upgrade", LintSeverity::Error, "Upgrades or refreshes the whole system.");
        }
        if SECURITY_OFF_RE.is_match(cmd) {
            push(&mut issues, "security-off", LintSeverity::Error, "Turns off a security check.");
        }
        if SYSTEM_PIP_NPM_RE.is_match(cmd) {
            push(&mut issues, "system-pip-npm", LintSeverity::Error, "Installs Python or Node packages into the system environment.");
        }
        if DISPLAY_MANAGER_RE.is_match(cmd) {
            push(&mut issues, "display-manager", LintSeverity::Error, "Enables a display manager.");
        }
        if SERVICES_RE.is_match(cmd) {
            push(&mut issues, "services", LintSeverity::Warning, "Changes services or login shell (not undone by rollback).");
        }
        if (CARGO_INSTALL_RE.is_match(cmd) && !CARGO_PIN_RE.is_match(cmd))
            || GO_LATEST_RE.is_match(cmd)
        {
            push(&mut issues, "cargo-go-unpinned", LintSeverity::Warning, "Builds whatever version is newest at install time.");
        }

        if let Some(clone) = parse_clone(cmd) {
            if !clone_pinned(&clone, &lines[idx..]) {
                push(&mut issues, "unpinned-clone", LintSeverity::Error, "Clones a moving branch without checkout pin.");
            }
        }
    }

    // Action-level warnings
    let mut warned_aur_distro = false;
    for &(step, cmd) in &lines {
        for action in classify_command(cmd, &data.source) {
            match action {
                InstallAction::Package { packages, aur: true } => {
                    if !warned_aur_distro
                        && data.distros.iter().any(|d| !ARCH_FAMILY.contains(&d.as_str()))
                    {
                        warned_aur_distro = true;
                        issues.push(LintIssue {
                            rule: "aur-other-distros",
                            severity: LintSeverity::Warning,
                            step: step.to_string(),
                            command: cmd.to_string(),
                            message: "AUR packages only install on Arch-based distros.",
                        });
                    }
                    if packages.iter().any(|p| p.ends_with("-git")) {
                        issues.push(LintIssue {
                            rule: "aur-git",
                            severity: LintSeverity::Warning,
                            step: step.to_string(),
                            command: cmd.to_string(),
                            message: "A -git AUR package builds latest commit, not source.ref.",
                        });
                    }
                }
                InstallAction::System { .. } => {
                    issues.push(LintIssue {
                        rule: "system-change",
                        severity: LintSeverity::Warning,
                        step: step.to_string(),
                        command: cmd.to_string(),
                        message: "Changes files outside home folder (not undone by rollback).",
                    });
                }
                InstallAction::Upstream { .. } => {
                    issues.push(LintIssue {
                        rule: "upstream-installer",
                        severity: LintSeverity::Warning,
                        step: step.to_string(),
                        command: cmd.to_string(),
                        message: "Runs the project's own installer.",
                    });
                }
                _ => {}
            }
        }
    }

    issues.sort_by_key(|i| match i.severity {
        LintSeverity::Error => 0,
        LintSeverity::Warning => 1,
    });
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Author, Install, InstallStep, Screenshot, Source};
    use serde::Deserialize;
    use std::collections::BTreeMap;

    #[derive(Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        name: String,
        commands: Vec<String>,
        expected_rules: Vec<String>,
    }

    fn base_config(commands: Vec<String>) -> ConfigData {
        ConfigData {
            schema: None,
            name: "Fixture Config".to_string(),
            author: Author {
                name: "alice".to_string(),
                github: "alice".to_string(),
                verified: None,
            },
            lang: "en".to_string(),
            summary: "Fixture summary for install-lint parity tests.".to_string(),
            description: None,
            license: "MIT".to_string(),
            version: None,
            updated_at: "2026-12-07".to_string(),
            distros: vec!["arch".to_string()],
            category: "dotfiles".to_string(),
            wm: "hyprland".to_string(),
            theme_style: "minimalist".to_string(),
            display_server: "wayland".to_string(),
            tags: vec![],
            specs: BTreeMap::new(),
            screenshots: vec![Screenshot {
                url: "/screenshots/fallback-terminal.svg".to_string(),
                alt: "Preview".to_string(),
                caption: None,
            }],
            source: Source {
                repo: "https://github.com/alice/dots".to_string(),
                git_ref: "a".repeat(40),
                readme: "README.md".to_string(),
            },
            install: Some(Install {
                script: None,
                steps: vec![InstallStep {
                    id: "deps".to_string(),
                    title: "Test".to_string(),
                    commands,
                }],
                packages: vec![],
            }),
            deploy: None,
            keybindings: vec![],
            review: None,
            example: false,
        }
    }

    #[test]
    fn matches_shared_install_lint_fixtures() {
        let raw = include_str!("../../../../tests/fixtures/install-lint-cases.json");
        let fixture: Fixture = serde_json::from_str(raw).unwrap();
        for case in fixture.cases {
            let cfg = base_config(case.commands);
            let errors: Vec<&str> = lint_install_steps(&cfg)
                .into_iter()
                .filter(|i| i.severity == LintSeverity::Error)
                .map(|i| i.rule)
                .collect();
            let expected: Vec<&str> = case.expected_rules.iter().map(String::as_str).collect();
            assert_eq!(errors, expected, "Failed lint fixture: {}", case.name);
        }
    }
}
