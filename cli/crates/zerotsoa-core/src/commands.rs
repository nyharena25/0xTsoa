use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::schema::{SESSION_RELOAD_RES, Source};

static PLACEHOLDER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[A-Za-z][\w-]*>").unwrap());
static XDG_OPEN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^xdg-open\s+(\S+)").unwrap());
static REBOOT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:sudo\s+)?(?:systemctl\s+)?(?:reboot|poweroff|shutdown)\b").unwrap());
static LOGOUT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:loginctl\s+terminate-|hyprctl\s+dispatch\s+exit\b|swaymsg\s+exit\b|i3-msg\s+exit\b)")
        .unwrap()
});
static PACMAN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^sudo\s+pacman\s+-S\w*\s+(\S.*)$").unwrap());
static NATIVE_PM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^sudo\s+(?:apt|apt-get|dnf|zypper)\s+install\s+(\S.*)$").unwrap());
static AUR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:yay|paru)\s+-S\w*\s+(\S.*)$").unwrap());
static CLONE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^git\s+clone\s+(\S.*)$").unwrap());
static COPY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^cp\s+(\S.*)$").unwrap());
static APPEND_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^echo\s+("[^"]*"|'[^']*')\s+>>\s+(\S+)$"#).unwrap());
static UPSTREAM_DOTSLASH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\./\S+(?:\s+[\w.=-]+)*$").unwrap());
static UPSTREAM_SHELL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:ba)?sh\s+(\S+)(?:\s+[\w.=-]+)*$").unwrap());
static UPSTREAM_MAKE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^make(?:\s+\S.*)?$").unwrap());
static UPSTREAM_BASH_C_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^bash\s+-c\s+\S.*$").unwrap());
static OTHER_DISTROS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^#\s*Other distros").unwrap());

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum InstallAction {
    Note { text: String },
    Package { packages: Vec<String>, aur: bool },
    Clone { args: String, dest: Option<String> },
    Copy { args: String, dest: String },
    Append { line: String, file: String },
    Upstream { command: String },
    System { command: String },
    Reload { command: String },
    Exec { command: String },
}

impl InstallAction {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Note { .. } => "note",
            Self::Package { .. } => "package",
            Self::Clone { .. } => "clone",
            Self::Copy { .. } => "copy",
            Self::Append { .. } => "append",
            Self::Upstream { .. } => "upstream",
            Self::System { .. } => "system",
            Self::Reload { .. } => "reload",
            Self::Exec { .. } => "exec",
        }
    }
}

pub fn strip_newlines(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

pub fn render_command(cmd: &str, source: &Source) -> String {
    cmd.replace("{{ref}}", &source.git_ref)
}

fn strip_shell_comment(s: &str) -> &str {
    s.find(" #").map_or(s, |i| &s[..i])
}

fn package_names(rest: &str) -> Vec<String> {
    strip_shell_comment(rest)
        .split_whitespace()
        .filter(|w| !w.is_empty() && !w.starts_with('-'))
        .map(ToString::to_string)
        .collect()
}

fn last_operand(args: &str) -> Option<String> {
    let words: Vec<&str> = args
        .split_whitespace()
        .filter(|w| !w.is_empty() && !w.starts_with('-'))
        .collect();
    if words.len() > 1 {
        words.last().map(|s| (*s).to_string())
    } else {
        None
    }
}

fn note_action(cmd: &str) -> Option<InstallAction> {
    if let Some(rest) = cmd.strip_prefix('#') {
        return Some(InstallAction::Note {
            text: rest.trim_start().to_string(),
        });
    }
    if PLACEHOLDER_RE.is_match(cmd) {
        return Some(InstallAction::Note {
            text: format!("Run manually (fill in the <placeholder>): {cmd}"),
        });
    }
    if let Some(caps) = XDG_OPEN_RE.captures(cmd) {
        return Some(InstallAction::Note {
            text: format!("Follow the upstream guide: {}", &caps[1]),
        });
    }
    if REBOOT_RE.is_match(cmd) {
        return Some(InstallAction::Note {
            text: "Reboot to finish: systemctl reboot".to_string(),
        });
    }
    if LOGOUT_RE.is_match(cmd) {
        return Some(InstallAction::Note {
            text: format!("Log out and back in to finish ({cmd})"),
        });
    }
    None
}

fn package_action(cmd: &str) -> Option<InstallAction> {
    if let Some(caps) = PACMAN_RE.captures(cmd) {
        return Some(InstallAction::Package {
            packages: package_names(&caps[1]),
            aur: false,
        });
    }
    if let Some(caps) = NATIVE_PM_RE.captures(cmd) {
        return Some(InstallAction::Package {
            packages: package_names(&caps[1]),
            aur: false,
        });
    }
    if let Some(caps) = AUR_RE.captures(cmd) {
        return Some(InstallAction::Package {
            packages: package_names(&caps[1]),
            aur: true,
        });
    }
    None
}

fn file_action(cmd: &str) -> Option<InstallAction> {
    if let Some(caps) = CLONE_RE.captures(cmd) {
        let args = caps[1].to_string();
        let dest = last_operand(&args);
        return Some(InstallAction::Clone { args, dest });
    }
    if let Some(caps) = COPY_RE.captures(cmd) {
        let args = caps[1].to_string();
        if let Some(dest) = last_operand(&args) {
            return Some(InstallAction::Copy { args, dest });
        }
    }
    if let Some(caps) = APPEND_RE.captures(cmd) {
        return Some(InstallAction::Append {
            line: caps[1].to_string(),
            file: caps[2].to_string(),
        });
    }
    None
}

fn is_upstream(cmd: &str) -> bool {
    let unsudo = cmd.strip_prefix("sudo ").unwrap_or(cmd).trim_start();
    if UPSTREAM_DOTSLASH_RE.is_match(unsudo)
        || UPSTREAM_MAKE_RE.is_match(unsudo)
        || UPSTREAM_BASH_C_RE.is_match(unsudo)
    {
        return true;
    }
    if let Some(caps) = UPSTREAM_SHELL_RE.captures(unsudo) {
        return &caps[1] != "-c";
    }
    false
}

fn command_action(cmd: &str) -> InstallAction {
    if SESSION_RELOAD_RES.iter().any(|re| re.is_match(cmd)) {
        return InstallAction::Reload {
            command: cmd.to_string(),
        };
    }
    if is_upstream(cmd) {
        return InstallAction::Upstream {
            command: cmd.to_string(),
        };
    }
    if cmd.starts_with("sudo ") {
        return InstallAction::System {
            command: cmd.to_string(),
        };
    }
    InstallAction::Exec {
        command: cmd.to_string(),
    }
}

fn classify_single(cmd: &str) -> Option<InstallAction> {
    if cmd.is_empty() || OTHER_DISTROS_RE.is_match(cmd) {
        return None;
    }
    note_action(cmd)
        .or_else(|| package_action(cmd))
        .or_else(|| file_action(cmd))
        .or_else(|| Some(command_action(cmd)))
}

/// Mirror of `classifyCommand` in `src/lib/commands.ts`.
pub fn classify_command(cmd: &str, source: &Source) -> Vec<InstallAction> {
    let rendered = strip_newlines(&render_command(cmd, source));
    let trimmed = rendered.trim();
    let parts: Vec<&str> = if trimmed.contains('"') || trimmed.contains('\'') {
        vec![trimmed]
    } else {
        trimmed.split("&&").map(str::trim).collect()
    };
    parts
        .into_iter()
        .filter_map(classify_single)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Fixture {
        source: Source,
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        command: String,
        expected_kinds: Vec<String>,
    }

    #[test]
    fn matches_shared_command_classify_fixtures() {
        let raw = include_str!("../../../../tests/fixtures/command-classify-cases.json");
        let fixture: Fixture = serde_json::from_str(raw).unwrap();
        for case in fixture.cases {
            let got: Vec<&str> = classify_command(&case.command, &fixture.source)
                .into_iter()
                .map(|a| a.kind_name())
                .collect();
            let expected: Vec<&str> = case.expected_kinds.iter().map(String::as_str).collect();
            assert_eq!(got, expected, "Failed fixture command: {}", case.command);
        }
    }
}
