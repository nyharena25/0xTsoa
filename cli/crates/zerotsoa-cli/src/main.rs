mod banner;
mod search_ui;
mod theme;
mod tui;

use std::collections::HashMap;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{Shell, generate};
use walkdir::WalkDir;
use zerotsoa_core::archive::fetch_and_extract_source;
use zerotsoa_core::commands::{InstallAction, classify_command};
use zerotsoa_core::compat::{
    CompatLevel, HostProfile, audit_config_matrix, detect_host_profile, evaluate_full_config,
    evaluate_index_entry, render_compat_bot_markdown,
};
use zerotsoa_core::deploy::{
    ConflictPolicy, DeployStrategy, PlannedFileState, TransactionLog, atomic_write_bytes,
    deploy_mappings, expand_deploy_mappings, find_incomplete_transactions, plan_mappings,
    rollback_transaction,
};
use zerotsoa_core::executor::{ExecOptions, execute_install_steps};
use zerotsoa_core::github::{
    DEFAULT_UPSTREAM_OWNER, DEFAULT_UPSTREAM_REPO, GithubClient, GithubError, clear_token,
    poll_device_token, request_device_code, resolve_token, save_token,
};
use zerotsoa_core::lint::{LintSeverity, lint_install_steps};
use zerotsoa_core::lockfile::{
    DriftState, LockedEntry, Lockfile, check_entry_drift, diff_entry_against_store, parse_bundle,
};
use zerotsoa_core::packages::{PackageMap, TranslatedPackage, parse_os_release};
use zerotsoa_core::paths::ZeroTsoaPaths;
use zerotsoa_core::publish::{build_config_draft, bump_manifest, discover_repo, slugify};
use zerotsoa_core::registry::{
    RegistryClient, RegistryError, SearchFilter, SearchSort, check_url_reachable,
    fetch_source_readme, fetch_url_sha256, search_entries,
};
use zerotsoa_core::schema::{ConfigData, id_from_path, is_valid_slug, validate_config};
use zerotsoa_core::taps::TapRegistry;

const LONG_ABOUT: &str = concat!(
    "0xTsoa (zerotsoa) [BETA v",
    env!("CARGO_PKG_VERSION"),
    "] — Reproducible Linux desktop ricing manager (https://0xtsoa.dev)\n\n",
    "Run `zerotsoa` with no arguments to launch the beginner-friendly guided terminal\n",
    "interface, or run any subcommand directly (instant install, compact search,\n",
    "compatibility checks, safe rollback, and creator publishing).\n\n",
    "Release Channel: Public Beta Pre-release — please report issues or feedback at\n",
    "https://github.com/nyharena25/0xTsoa/issues"
);

const AFTER_HELP: &str = "\
Quick Start:
  zerotsoa                              Launch full beginner-friendly TUI (auto-detects OS)
  zerotsoa search [query]               Open compact inline search bar [search | filter | type | sort]
  zerotsoa add <author>/<slug> -y       Instant install without opening search or TUI
  zerotsoa install <author>/<slug> -n   Preview install plan & conflicts (--dry-run)
  zerotsoa filter --compatible          List only setups compatible with this laptop/OS
  zerotsoa compat [author/slug]         Detect OS & check compatibility across registry or one setup
  zerotsoa installed                    Show all currently installed ricing setups
  zerotsoa remove <author>/<slug>       Remove one installed setup and restore prior files
  zerotsoa uninstall                    Uninstall installed setups one by one interactively
  zerotsoa uninstall --all              Uninstall every setup installed via zerotsoa

Interactive Shortcuts (TUI & Compact Search):
  Type        Filter results live       Ctrl+U       Clear search box
  Up / Down   Move orange [*] cursor    Enter/Click  Open details / install
  Tab / F2    Toggle compatible/all OS  F3 / F4      Cycle type / sort order
  Backspace   Go back one screen        Esc          Quit immediately from any page

Offline Support:
  Local commands work with zero internet: installed, status, diff, history,
  rollback, remove, uninstall, validate, bundle export, tap list.
  Discovery commands (ui, search, filter, compat) fall back to cached/local
  registry data with an offline notice when disconnected.

More Help:
  Run `zerotsoa <command> --help` for all flags on any command
  (for example: `zerotsoa add --help`, `zerotsoa publish --help`, `zerotsoa registry --help`).";

#[derive(Debug, Parser)]
#[command(
    name = "zerotsoa",
    version,
    about = "Reproducible Linux desktop configuration manager for 0xTsoa [BETA] (https://0xtsoa.dev)",
    long_about = LONG_ABOUT,
    after_help = AFTER_HELP
)]
struct Cli {
    /// Emit machine-readable JSON on stdout
    #[arg(long, global = true)]
    json: bool,

    /// Suppress non-essential output
    #[arg(short, long, global = true)]
    quiet: bool,

    /// Increase diagnostic verbosity (-v, -vv)
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    verbose: u8,

    /// Disable ANSI colors (also honors NO_COLOR)
    #[arg(long, global = true)]
    no_color: bool,

    /// Skip the launch 0xTsoa BD-Brick banner animation
    #[arg(long, global = true, env = "ZEROTSOA_NO_ANIM")]
    no_anim: bool,

    /// Override registry origin URL (supports https:// and file://)
    #[arg(long, global = true, env = "SITE_URL", default_value = "https://0xtsoa.dev")]
    registry: String,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SortArg {
    Votes,
    Stars,
    Updated,
}

impl From<SortArg> for SearchSort {
    fn from(value: SortArg) -> Self {
        match value {
            SortArg::Votes => Self::Votes,
            SortArg::Stars => Self::Stars,
            SortArg::Updated => Self::Updated,
        }
    }
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Launch the interactive beginner-friendly terminal interface
    #[command(visible_alias = "tui")]
    Ui {
        /// Show all setups instead of filtering to compatible OS setups by default
        #[arg(long)]
        all: bool,
        #[arg(long)]
        offline: bool,
    },

    /// Search indexed desktop configurations (opens compact interactive search bar in TTY)
    Search {
        #[arg(num_args = 0..)]
        query: Vec<String>,
        #[arg(long)]
        wm: Option<String>,
        #[arg(long)]
        distro: Option<String>,
        #[arg(long)]
        style: Option<String>,
        #[arg(long = "type", visible_alias = "category")]
        category: Option<String>,
        #[arg(long, value_enum, default_value_t = SortArg::Votes)]
        sort: SortArg,
        /// Show all OS entries instead of only compatible ones in interactive mode
        #[arg(long)]
        all: bool,
        /// Print a plain table instead of opening the compact interactive search bar
        #[arg(long)]
        plain: bool,
        #[arg(long)]
        offline: bool,
    },

    /// Inspect one registry configuration (<author>/<slug>)
    Info {
        id: String,
        #[arg(long)]
        readme: bool,
        #[arg(long)]
        steps: bool,
        #[arg(long)]
        offline: bool,
    },

    /// Filter configurations by type, WM, distro, style, or OS compatibility
    Filter {
        #[arg(long)]
        wm: Option<String>,
        #[arg(long = "type", visible_alias = "category")]
        category: Option<String>,
        #[arg(long)]
        distro: Option<String>,
        #[arg(long)]
        style: Option<String>,
        /// Show only setups compatible with this laptop/OS
        #[arg(long)]
        compatible: bool,
        #[arg(long, value_enum, default_value_t = SortArg::Votes)]
        sort: SortArg,
        #[arg(long)]
        offline: bool,
    },

    /// Directly add (install) a configuration by <author>/<slug>
    Add {
        id: String,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
        #[arg(long)]
        link: bool,
        #[arg(long)]
        skip_packages: bool,
        #[arg(long = "ref")]
        git_ref: Option<String>,
        #[arg(long)]
        offline: bool,
    },

    /// Install a configuration safely with backup, conflict checks, and rollback
    Install {
        id: String,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
        /// Deploy via store-backed symlinks instead of default copy mode
        #[arg(long)]
        link: bool,
        #[arg(long)]
        skip_packages: bool,
        #[arg(long = "ref")]
        git_ref: Option<String>,
        #[arg(long)]
        sandbox_preview: bool,
        #[arg(long)]
        offline: bool,
    },

    /// Update installed configurations to the latest pinned commit SHA
    Update {
        id: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
    },

    /// Remove an installed configuration directly and restore prior files
    Remove {
        id: String,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
    },

    /// Uninstall installed ricing (one-by-one interactively, a specific id, or --all)
    Uninstall {
        id: Option<String>,
        /// Uninstall every ricing setup installed via zerotsoa
        #[arg(long)]
        all: bool,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
    },

    /// Show all currently installed ricing setups
    #[command(visible_alias = "list")]
    Installed,

    /// Detect this laptop's OS and check setup compatibility
    #[command(visible_alias = "check-compat")]
    Compat {
        /// Optional configuration <author>/<slug> for a deep package & OS check
        id: Option<String>,
        /// Simulate another distro (e.g. arch, fedora, ubuntu, nixos)
        #[arg(long)]
        distro: Option<String>,
        /// Only display compatible setups when checking the full registry
        #[arg(long)]
        only_compatible: bool,
        #[arg(long)]
        offline: bool,
    },

    /// Switch active desktop configuration cleanly
    Switch {
        id: String,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
    },

    /// Show installed configurations and local file drift
    Status,

    /// Show unified diffs between live dotfiles and installed store snapshots
    Diff { id: Option<String> },

    /// List deployment and rollback transaction history
    History { id: Option<String> },

    /// Roll back a deployment transaction (defaults to latest)
    Rollback {
        tx_id: Option<String>,
        #[arg(long)]
        recover: bool,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
    },

    /// Export or apply reproducible Zerotsoafile.toml bundles
    Bundle {
        #[command(subcommand)]
        action: BundleAction,
    },

    /// Manage custom 0xTsoa-compatible registries
    Tap {
        #[command(subcommand)]
        action: TapAction,
    },

    /// Authenticate with GitHub (OAuth Device Flow or token)
    Login {
        #[arg(long)]
        with_token: bool,
    },

    /// Remove stored GitHub credentials
    Logout,

    /// Show currently authenticated GitHub user
    Whoami,

    /// Discover, validate, and open a PR against 0xTsoa:dev from a dotfiles repo
    Publish {
        #[arg(default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        summary: Option<String>,
        #[arg(long, default_value = "minimalist")]
        style: String,
        #[arg(long = "distro", num_args = 1..)]
        distros: Vec<String>,
        /// Save generated config to .0xtsoa.json for repeatable --bump updates
        #[arg(long)]
        save_manifest: bool,
        #[arg(long)]
        bump: bool,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(long)]
        via_issue: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
    },

    /// Validate local configuration JSON files with CI parity
    Validate {
        #[arg(long)]
        scripts: bool,
        #[arg(long)]
        network: bool,
        #[arg(long, num_args = 1..)]
        only: Vec<PathBuf>,
    },

    /// Generate shell completion scripts
    Completions { shell: CompletionShell },

    /// Preview the 0xTsoa BD-Brick terminal banner and animation
    Banner,

    /// Maintainer and CI registry commands (replaces scripts/*.ts)
    Registry {
        #[command(subcommand)]
        action: RegistryAction,
    },
}

#[derive(Debug, Subcommand)]
enum BundleAction {
    Export,
    Apply {
        file: PathBuf,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
        #[arg(long)]
        link: bool,
        #[arg(long)]
        force: bool,
    },
}

#[derive(Debug, Subcommand)]
enum TapAction {
    Add { repo: String },
    Remove { repo: String },
    List,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    Elvish,
}

#[derive(Debug, Subcommand)]
enum RegistryAction {
    /// Validate configs/<author>/<slug>.json files (scripts/validate-configs.ts)
    Validate {
        #[arg(long)]
        scripts: bool,
        #[arg(long)]
        network: bool,
        #[arg(long, num_args = 1..)]
        only: Vec<PathBuf>,
    },
    /// Generate or verify schema/config.schema.json (scripts/generate-schema.ts)
    Schema {
        #[arg(long)]
        check: bool,
    },
    /// Convert a new-config GitHub issue into JSON (scripts/issue-to-config.ts)
    IssueToConfig {
        issue_body_file: PathBuf,
        github_author: String,
        issue_number: Option<u64>,
    },
    /// Apply author verification from a claim issue (scripts/claim-entry.ts)
    ClaimEntry {
        issue_body_file: PathBuf,
        issue_opener: String,
        issue_number: u64,
    },
    /// Verify ownership on an entry edit/removal issue (scripts/entry-change.ts)
    EntryChange {
        issue_body_file: PathBuf,
        issue_opener: String,
    },
    /// Sync source.ref, version tags, and repo stats (scripts/sync-upstream.ts)
    SyncUpstream {
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(long, num_args = 1..)]
        only: Vec<String>,
    },
    /// Fetch vote counts into src/generated/votes.json (scripts/fetch-votes.ts)
    Votes,
    /// Ensure every config has a closed vote issue (scripts/ensure-vote-issues.ts)
    VoteIssues {
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
    /// Check canonicals, sitemaps, and redirects on live site (scripts/check-live.ts)
    CheckLive,
    /// Submit changed or all sitemap URLs to IndexNow (scripts/indexnow.ts)
    Indexnow {
        #[arg(long)]
        changed_since: Option<String>,
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
    /// Generate outreach/messages.md and outreach/authors.csv (scripts/outreach.ts)
    Outreach {
        #[arg(long)]
        github: bool,
        #[arg(long, default_value = "outreach/sent.txt")]
        sent: PathBuf,
        #[arg(long, default_value_t = 10)]
        batch_size: usize,
    },
    /// Audit config compatibility across Linux distros (used by PR Compatibility Bot)
    CompatBot {
        /// Output a GitHub PR-ready Markdown report
        #[arg(long)]
        markdown: bool,
        /// Optional list of config JSON files to audit (defaults to all configs/*/*.json)
        #[arg(long, num_args = 1..)]
        only: Vec<PathBuf>,
    },
}

fn is_running_as_root() -> bool {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return false;
    };
    status.lines().any(|line| {
        line.strip_prefix("Uid:")
            .and_then(|rest| rest.split_whitespace().nth(1))
            .is_some_and(|euid| euid == "0")
    })
}

fn detect_host_distro() -> String {
    fs::read_to_string("/etc/os-release")
        .map(|raw| parse_os_release(&raw).0)
        .unwrap_or_else(|_| "unknown".to_string())
}

fn confirm_prompt(question: &str, auto_yes: bool) -> bool {
    if auto_yes {
        return true;
    }
    print!("{question} [y/N] ");
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn collect_config_files(configs_dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in WalkDir::new(configs_dir)
        .min_depth(2)
        .max_depth(2)
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_file()
            && entry.path().extension().and_then(|e| e.to_str()) == Some("json")
        {
            files.push(entry.into_path());
        }
    }
    files.sort();
    files
}

fn run_validate(
    only: &[PathBuf],
    check_scripts: bool,
    check_network: bool,
    json_out: bool,
    quiet: bool,
) -> Result<ExitCode> {
    let configs_dir = PathBuf::from("configs");
    let all_files = if configs_dir.is_dir() {
        collect_config_files(&configs_dir)
    } else {
        Vec::new()
    };

    let mut errors = 0usize;
    let mut warnings = 0usize;

    let mut seen: HashMap<String, String> = HashMap::new();
    for file in &all_files {
        if let Some(parsed) = id_from_path(file) {
            let lower = parsed.id.to_ascii_lowercase();
            if let Some(prev) = seen.insert(lower, parsed.id.clone()) {
                eprintln!("  x Collision: '{}' conflicts with '{}'", parsed.id, prev);
                errors += 1;
            }
        }
    }

    let targets: Vec<PathBuf> = if only.is_empty() {
        all_files
    } else {
        only.to_vec()
    };

    for file in &targets {
        let parsed_id = id_from_path(file);
        if let Some(id) = &parsed_id {
            if !is_valid_slug(&id.slug) {
                eprintln!("  x {}: invalid slug '{}'", file.display(), id.slug);
                errors += 1;
            }
        }

        let raw = match fs::read_to_string(file) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("  x {}: cannot read file: {e}", file.display());
                errors += 1;
                continue;
            }
        };

        let data: ConfigData = match serde_json::from_str(&raw) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("  x {}: invalid JSON/schema: {e}", file.display());
                errors += 1;
                continue;
            }
        };

        let expected_author = parsed_id.as_ref().map(|p| p.author.as_str());
        for err in validate_config(&data, expected_author) {
            eprintln!("  x {}: {err}", file.display());
            errors += 1;
        }

        for issue in lint_install_steps(&data) {
            match issue.severity {
                LintSeverity::Error => {
                    eprintln!(
                        "  x {}: [{}] {}: `{}` — {}",
                        file.display(),
                        issue.rule,
                        issue.step,
                        issue.command,
                        issue.message
                    );
                    errors += 1;
                }
                LintSeverity::Warning => {
                    warnings += 1;
                    if !only.is_empty() && !quiet && !json_out {
                        eprintln!(
                            "  ! {}: [{}] {}: {}",
                            file.display(),
                            issue.rule,
                            issue.step,
                            issue.message
                        );
                    }
                }
            }
        }

        if check_scripts {
            if let Some(script) = data.install.as_ref().and_then(|i| i.script.as_ref()) {
                match fetch_url_sha256(&script.url) {
                    Ok(actual) if actual.eq_ignore_ascii_case(&script.sha256) => {}
                    Ok(actual) => {
                        eprintln!(
                            "  x {}: install.script sha256 mismatch for {}: expected {}, got {}",
                            file.display(),
                            script.url,
                            script.sha256,
                            actual
                        );
                        errors += 1;
                    }
                    Err(e) => {
                        eprintln!(
                            "  x {}: could not fetch install.script {}: {e}",
                            file.display(),
                            script.url
                        );
                        errors += 1;
                    }
                }
            }
        }

        if check_network {
            if let Err(e) = check_url_reachable(&data.source.repo) {
                eprintln!(
                    "  x {}: source.repo unreachable ({}): {e}",
                    file.display(),
                    data.source.repo
                );
                errors += 1;
            }
            for shot in &data.screenshots {
                if let Err(e) = check_url_reachable(&shot.url) {
                    eprintln!(
                        "  x {}: screenshot unreachable ({}): {e}",
                        file.display(),
                        shot.url
                    );
                    errors += 1;
                }
            }
        }
    }

    if json_out {
        println!(
            "{}",
            serde_json::json!({
                "checked": targets.len(),
                "errors": errors,
                "warnings": warnings,
                "ok": errors == 0
            })
        );
    } else if !quiet {
        println!(
            "Checked {} config(s): {} error(s), {} warning(s).",
            targets.len(),
            errors,
            warnings
        );
    }

    Ok(if errors == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[allow(clippy::too_many_arguments)]
fn run_search(
    registry_url: &str,
    filter: SearchFilter,
    show_all: bool,
    plain: bool,
    offline: bool,
    json_out: bool,
) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let client = RegistryClient::new(registry_url, &paths);
    let loaded = match client.fetch_index_with_taps(&paths, offline) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    let index = loaded.index;

    if !plain && !json_out && io::stdout().is_terminal() {
        let host = detect_host_profile();
        let outcome = search_ui::run_compact_search(
            index,
            host,
            loaded.offline_notice,
            filter.query,
            filter.category,
            filter.sort,
            !show_all,
        )?;
        return match outcome {
            search_ui::SearchOutcome::Quit => Ok(ExitCode::SUCCESS),
            search_ui::SearchOutcome::Install(id) => run_install(
                registry_url,
                &id,
                InstallFlags {
                    offline,
                    ..Default::default()
                },
            ),
        };
    }

    if let Some(notice) = &loaded.offline_notice {
        if !json_out {
            eprintln!("! {notice}");
        }
    }

    let hits = search_entries(&index, &filter);

    if json_out {
        println!("{}", serde_json::to_string_pretty(&hits)?);
        return Ok(ExitCode::SUCCESS);
    }

    if hits.is_empty() {
        println!("No matching configurations found.");
        return Ok(ExitCode::SUCCESS);
    }

    println!(
        "{:<36} {:<11} {:<11} {:<6} {:>6}  SUMMARY",
        "ID", "CATEGORY", "WM", "TIER", "STARS"
    );
    for e in &hits {
        let tier = e.tier.map_or_else(|| "-".to_string(), |t| format!("T{t}"));
        let summary = if e.summary.len() > 64 {
            format!("{}...", &e.summary[..61])
        } else {
            e.summary.clone()
        };
        println!(
            "{:<36} {:<11} {:<11} {:<6} {:>6}  {}",
            e.id, e.category, e.wm, tier, e.stars, summary
        );
    }
    println!("\n{} result(s) from {}.", hits.len(), index.registry);
    Ok(ExitCode::SUCCESS)
}

fn run_info(
    registry_url: &str,
    id: &str,
    show_readme: bool,
    show_steps: bool,
    offline: bool,
    json_out: bool,
) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let client = RegistryClient::new(registry_url, &paths);
    let loaded = match client.fetch_index_with_taps(&paths, offline) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    if let Some(notice) = &loaded.offline_notice {
        if !json_out {
            eprintln!("! {notice}");
        }
    }
    if !json_out {
        for w in &loaded.tap_warnings {
            eprintln!("! {w}");
        }
    }
    let Some(meta) = loaded
        .index
        .entries
        .iter()
        .find(|e| e.id.eq_ignore_ascii_case(id))
        .cloned()
    else {
        eprintln!("Configuration '{id}' not found in registry.");
        return Ok(ExitCode::FAILURE);
    };
    let origin_client = loaded.client_for(&meta.id, registry_url, &paths);
    let cfg = match origin_client.fetch_config_verified(&meta.id, Some(&meta.config_sha256), offline) {
        Ok(c) => c,
        Err(RegistryError::ChecksumMismatch { .. }) => {
            eprintln!("Integrity check failed for '{}'.", meta.id);
            return Ok(ExitCode::from(5));
        }
        Err(e) => return Err(e.into()),
    };

    let readme_text = if show_readme {
        if offline {
            if !json_out {
                eprintln!("! Offline mode active — cannot fetch remote README from {}.", cfg.source.repo);
            }
            None
        } else {
            match fetch_source_readme(&cfg.source) {
                Ok(text) => Some(text),
                Err(e) => {
                    if !json_out {
                        eprintln!("! Could not fetch README: {e}");
                    }
                    None
                }
            }
        }
    } else {
        None
    };

    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "index": meta,
                "config": cfg,
                "readme": readme_text
            }))?
        );
        return Ok(ExitCode::SUCCESS);
    }

    println!("{} ({})", cfg.name, meta.id);
    println!(
        "  Author:   {} (@{}){}",
        cfg.author.name,
        cfg.author.github,
        if meta.author.verified { " [verified]" } else { "" }
    );
    println!("  Summary:  {}", cfg.summary);
    println!("  Source:   {} @ {}", cfg.source.repo, cfg.source.git_ref);
    println!(
        "  Platform: {} | {} | {} | distros: {}",
        cfg.category,
        cfg.wm,
        cfg.display_server,
        cfg.distros.join(", ")
    );
    println!(
        "  Stats:    ★ {} | ▲ {} | tier: {} | license: {}",
        meta.stars,
        meta.votes,
        meta.tier.map_or_else(|| "manual".to_string(), |t| format!("Tier {t}")),
        cfg.license
    );

    if show_steps {
        if let Some(deploy) = &cfg.deploy {
            println!("\nDeclarative Deploy (Tier 1, strategy={}):", deploy.strategy);
            for m in &deploy.mappings {
                println!("  [map] {} -> {}", m.from, m.to);
            }
        }
        if let Some(install) = &cfg.install {
            for step in &install.steps {
                println!("\n[{}] {}", step.id, step.title);
                for cmd in &step.commands {
                    for action in classify_command(cmd, &cfg.source) {
                        println!("  [{:<8}] {}", action.kind_name(), cmd);
                    }
                }
            }
        }
    }
    if let Some(readme) = readme_text {
        println!("\n--- README ({}) ---\n{}", cfg.source.readme, readme);
    }
    Ok(ExitCode::SUCCESS)
}

#[derive(Debug, Default)]
struct InstallFlags {
    dry_run: bool,
    force: bool,
    yes: bool,
    link: bool,
    skip_packages: bool,
    ref_override: Option<String>,
    sandbox_preview: bool,
    offline: bool,
    json_out: bool,
}

fn run_install(registry_url: &str, id: &str, flags: InstallFlags) -> Result<ExitCode> {
    let InstallFlags {
        dry_run,
        force,
        yes,
        link,
        skip_packages,
        ref_override,
        sandbox_preview,
        offline,
        json_out,
    } = flags;
    if is_running_as_root() {
        eprintln!("Refusing to run as root (EUID=0). Run as your normal user.");
        return Ok(ExitCode::FAILURE);
    }
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };

    let client = RegistryClient::new(registry_url, &paths);
    let loaded = match client.fetch_index_with_taps(&paths, offline) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    if let Some(notice) = &loaded.offline_notice {
        if !json_out {
            eprintln!("! {notice}");
        }
    }
    if !json_out {
        for w in &loaded.tap_warnings {
            eprintln!("! {w}");
        }
    }
    let Some(meta) = loaded
        .index
        .entries
        .iter()
        .find(|e| e.id.eq_ignore_ascii_case(id))
        .cloned()
    else {
        eprintln!("Configuration '{id}' not found in registry.");
        return Ok(ExitCode::FAILURE);
    };

    let origin_client = loaded.client_for(&meta.id, registry_url, &paths);
    let mut cfg = match origin_client.fetch_config_verified(&meta.id, Some(&meta.config_sha256), offline) {
        Ok(c) => c,
        Err(RegistryError::ChecksumMismatch { path, expected, actual }) => {
            eprintln!("Integrity check failed for {path}: expected {expected}, got {actual}");
            return Ok(ExitCode::from(5));
        }
        Err(e) => return Err(e.into()),
    };

    if let Some(custom_ref) = ref_override {
        eprintln!("Warning: overriding pinned ref {} with {custom_ref}", cfg.source.git_ref);
        cfg.source.git_ref = custom_ref;
    }

    let host_distro = detect_host_distro();
    let pkg_map: Option<PackageMap> = client.fetch_packages(offline).ok();
    let strategy = if link {
        DeployStrategy::Symlink
    } else {
        DeployStrategy::Copy
    };

    // Tier 1 declarative deploy path
    if let Some(deploy) = &cfg.deploy {
        if !json_out {
            println!("[zerotsoa] {} ({}) — Tier 1 Native Declarative", cfg.name, meta.id);
            println!("  Source:   {} @ {}", cfg.source.repo, cfg.source.git_ref);
            println!("  Strategy: {:?} | Host distro: {}", strategy, host_distro);
        }

        if !skip_packages {
            if let Some(pkgs) = &deploy.packages {
                let mut requested: Vec<String> = Vec::new();
                if let Some(common) = pkgs.get("common") {
                    requested.extend(common.iter().cloned());
                }
                if let Some(specific) = pkgs.get(&host_distro) {
                    requested.extend(specific.iter().cloned());
                }
                for p in &requested {
                    let display = pkg_map.as_ref().map_or_else(
                        || p.clone(),
                        |m| match m.translate(p, &host_distro) {
                            TranslatedPackage::Mapped(list) => list.join(", "),
                            TranslatedPackage::Unavailable => format!("{p} (unavailable on {host_distro})"),
                            TranslatedPackage::Unmapped(raw) => raw,
                        },
                    );
                    if !json_out {
                        println!("  [package] {display}");
                    }
                }
            }
        }

        // Check if source archive is already extracted in package store; fetch if needed.
        let pkg_root = paths.packages_dir().join(&meta.id).join(&cfg.source.git_ref);
        let resolved_root = if pkg_root.is_dir() {
            pkg_root
        } else if dry_run && offline {
            if !json_out {
                for m in &deploy.mappings {
                    println!("  [plan]    {} -> {}", m.from, m.to);
                }
                println!("\nDry run (offline): nothing was changed.");
            }
            return Ok(ExitCode::SUCCESS);
        } else {
            match fetch_and_extract_source(&paths, &meta.id, &cfg.source) {
                Ok(root) => root,
                Err(e) => {
                    eprintln!("Error: {e}");
                    return Ok(ExitCode::FAILURE);
                }
            }
        };

        let expanded = expand_deploy_mappings(&resolved_root, &deploy.mappings)?;
        let plan = plan_mappings(&paths, &expanded, strategy)?;

        if json_out && dry_run {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "id": meta.id,
                    "ref": cfg.source.git_ref,
                    "tier": 1,
                    "strategy": strategy,
                    "dryRun": true,
                    "operations": plan
                }))?
            );
            return Ok(ExitCode::SUCCESS);
        }

        let mut conflicts = 0usize;
        for op in &plan {
            match &op.state {
                PlannedFileState::New => {
                    if !json_out {
                        println!("  [new]      {}", op.target_tilde);
                    }
                }
                PlannedFileState::Identical => {
                    if !json_out {
                        println!("  [same]     {}", op.target_tilde);
                    }
                }
                PlannedFileState::Conflict { diff } => {
                    conflicts += 1;
                    if !json_out {
                        println!("  [conflict] {}", op.target_tilde);
                        if let Some(d) = diff {
                            for line in d.lines().take(25) {
                                println!("             {line}");
                            }
                        }
                    }
                }
            }
        }

        if dry_run {
            println!("\nDry run: nothing was changed ({conflicts} conflict(s)).");
            return Ok(ExitCode::SUCCESS);
        }

        if !confirm_prompt("Apply this deployment plan?", yes) {
            println!("Cancelled. Nothing was changed.");
            return Ok(ExitCode::SUCCESS);
        }

        let policy = if force {
            ConflictPolicy::Replace
        } else {
            ConflictPolicy::Keep
        };
        let report = deploy_mappings(
            &paths,
            &meta.id,
            &cfg.source.git_ref,
            &expanded,
            strategy,
            policy,
        )?;

        let mut lock = Lockfile::load(&paths)?;
        lock.entries.insert(
            meta.id.clone(),
            LockedEntry {
                repo: cfg.source.repo.clone(),
                git_ref: cfg.source.git_ref.clone(),
                version: cfg.version.clone(),
                tier: 1,
                strategy,
                last_tx: report.tx_id.clone(),
                packages_added: vec![],
                files: report.deployed_files,
            },
        );
        lock.save(&paths)?;

        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": true,
                    "id": meta.id,
                    "txId": report.tx_id,
                    "applied": report.applied,
                    "identical": report.identical,
                    "keptConflicts": report.kept_conflicts.len()
                }))?
            );
        } else {
            println!(
                "\nInstalled {} (tx: {}, {} applied, {} unchanged, {} kept).",
                meta.id,
                report.tx_id,
                report.applied,
                report.identical,
                report.kept_conflicts.len()
            );
            println!("Undo with: zerotsoa rollback {}", report.tx_id);
        }
        return Ok(ExitCode::SUCCESS);
    }

    // Legacy install.steps path (Tier 1/2/3 preview & plan)
    let tier_label = meta
        .tier
        .map_or_else(|| "Manual".to_string(), |t| format!("Tier {t}"));
    let mut actions_out = Vec::new();
    if let Some(install) = &cfg.install {
        for step in &install.steps {
            for cmd in &step.commands {
                for action in classify_command(cmd, &cfg.source) {
                    actions_out.push((step.id.clone(), action));
                }
            }
        }
    }

    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "id": meta.id,
                "ref": cfg.source.git_ref,
                "tier": meta.tier,
                "hostDistro": host_distro,
                "dryRun": dry_run,
                "actions": actions_out.iter().map(|(s, a)| serde_json::json!({ "step": s, "action": a })).collect::<Vec<_>>()
            }))?
        );
        return Ok(ExitCode::SUCCESS);
    }

    println!("[zerotsoa] {} ({}) — {}", cfg.name, meta.id, tier_label);
    println!("  Source: {} @ {}", cfg.source.repo, cfg.source.git_ref);
    println!("  Host:   {host_distro}");
    println!("\nPlan:");
    for (step, action) in &actions_out {
        match action {
            InstallAction::Package { packages, aur } if !skip_packages => {
                for p in packages {
                    let note = if *aur && !matches!(host_distro.as_str(), "arch" | "endeavouros" | "manjaro") {
                        format!("{p} (AUR — Arch-based only)")
                    } else if let Some(map) = &pkg_map {
                        match map.translate(p, &host_distro) {
                            TranslatedPackage::Mapped(list) => list.join(", "),
                            TranslatedPackage::Unavailable => format!("{p} (unavailable on {host_distro})"),
                            TranslatedPackage::Unmapped(raw) => raw,
                        }
                    } else {
                        p.clone()
                    };
                    println!("  [{step:<8}] [package]  {note}");
                }
            }
            InstallAction::Package { .. } => {
                println!("  [{step:<8}] [skipped]  packages (--skip-packages)");
            }
            InstallAction::Note { text } => {
                println!("  [{step:<8}] [manual]   {text}");
            }
            InstallAction::Clone { args, .. } => {
                println!("  [{step:<8}] [clone]    git clone {args}");
            }
            InstallAction::Copy { args, .. } => {
                println!("  [{step:<8}] [copy]     cp {args}");
            }
            InstallAction::Append { line, file } => {
                println!("  [{step:<8}] [append]   {file} += {line}");
            }
            InstallAction::Upstream { command } => {
                println!("  [{step:<8}] [upstream] {command}");
            }
            InstallAction::System { command } => {
                println!("  [{step:<8}] [system]   {command} (sudo, not undone by rollback)");
            }
            InstallAction::Reload { command } => {
                println!("  [{step:<8}] [reload]   {command}");
            }
            InstallAction::Exec { command } => {
                println!("  [{step:<8}] [run]      {command}");
            }
        }
    }

    if dry_run {
        println!("\nDry run: nothing was changed.");
        return Ok(ExitCode::SUCCESS);
    }

    let host = detect_host_profile();

    if sandbox_preview {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let sb_dir = std::env::temp_dir().join(format!("zerotsoa-sandbox-{nanos}"));
        println!(
            "\n[sandbox-preview] Running file actions inside isolated directory {} (real $HOME and OS untouched)...",
            sb_dir.display()
        );
        let res = execute_install_steps(
            &paths,
            &meta.id,
            &cfg,
            &host,
            pkg_map.as_ref(),
            &actions_out,
            &ExecOptions {
                skip_packages: true,
                force: true,
                quiet: false,
                sandbox_home: Some(sb_dir.clone()),
            },
        );
        let _ = fs::remove_dir_all(&sb_dir);
        return match res {
            Ok(report) => {
                println!(
                    "\nSandbox preview complete ({} step(s) simulated, {} file(s) would be created):",
                    report.steps_run,
                    report.sandbox_files.len()
                );
                for f in &report.sandbox_files {
                    println!("  + {f}");
                }
                Ok(ExitCode::SUCCESS)
            }
            Err(e) => {
                eprintln!("Sandbox preview failed: {e}");
                Ok(ExitCode::FAILURE)
            }
        };
    }

    if !confirm_prompt(
        &format!("Execute {} ({tier_label}) installation plan now?", meta.id),
        yes,
    ) {
        println!("Cancelled. Nothing was changed.");
        return Ok(ExitCode::SUCCESS);
    }

    let report = match execute_install_steps(
        &paths,
        &meta.id,
        &cfg,
        &host,
        pkg_map.as_ref(),
        &actions_out,
        &ExecOptions {
            skip_packages,
            force,
            quiet: json_out,
            sandbox_home: None,
        },
    ) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };

    let mut lock = Lockfile::load(&paths)?;
    lock.entries.insert(
        meta.id.clone(),
        LockedEntry {
            repo: cfg.source.repo.clone(),
            git_ref: cfg.source.git_ref.clone(),
            version: cfg.version.clone(),
            tier: meta.tier.unwrap_or(2),
            strategy: DeployStrategy::Copy,
            last_tx: report.tx_id.clone(),
            packages_added: report.packages_added.clone(),
            files: report.deployed_files.clone(),
        },
    );
    lock.save(&paths)?;

    println!(
        "\nInstalled {} (tx: {}, {} step(s) executed, {} tracked file(s), {} package(s)).",
        meta.id,
        report.tx_id,
        report.steps_run,
        report.deployed_files.len(),
        report.packages_added.len()
    );
    println!("Undo tracked file changes with: zerotsoa rollback {}", report.tx_id);
    Ok(ExitCode::SUCCESS)
}

fn run_status(json_out: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let lock = Lockfile::load(&paths)?;
    let mut rows = Vec::new();
    for (id, entry) in &lock.entries {
        let drifts = check_entry_drift(&paths, entry);
        let clean = drifts.iter().filter(|d| d.state == DriftState::Clean).count();
        let modified = drifts.iter().filter(|d| d.state == DriftState::Modified).count();
        let missing = drifts.iter().filter(|d| d.state == DriftState::Missing).count();
        rows.push(serde_json::json!({
            "id": id,
            "ref": entry.git_ref,
            "tier": entry.tier,
            "strategy": entry.strategy,
            "lastTx": entry.last_tx,
            "clean": clean,
            "modified": modified,
            "missing": missing
        }));
    }

    if json_out {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(ExitCode::SUCCESS);
    }
    if lock.entries.is_empty() {
        println!("No configurations installed yet (lockfile: {}).", paths.lock_file().display());
        return Ok(ExitCode::SUCCESS);
    }

    println!("{:<32} {:<9} {:<8} {:<10} DRIFT", "ENTRY", "REF", "MODE", "TX");
    for (id, entry) in &lock.entries {
        let drifts = check_entry_drift(&paths, entry);
        let modified = drifts.iter().filter(|d| d.state == DriftState::Modified).count();
        let missing = drifts.iter().filter(|d| d.state == DriftState::Missing).count();
        let status = if modified == 0 && missing == 0 {
            format!("clean ({} files)", drifts.len())
        } else {
            format!("{modified} modified, {missing} missing")
        };
        println!(
            "{:<32} {:<9} {:<8} {:<10} {}",
            id,
            &entry.git_ref[..entry.git_ref.len().min(7)],
            format!("{:?}", entry.strategy).to_lowercase(),
            &entry.last_tx[..entry.last_tx.len().min(10)],
            status
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn run_diff(filter_id: Option<&str>, json_out: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let lock = Lockfile::load(&paths)?;
    let mut all_diffs = Vec::new();
    for (id, entry) in &lock.entries {
        if filter_id.is_some_and(|f| f != id) {
            continue;
        }
        for (rel, diff) in diff_entry_against_store(&paths, id, entry) {
            all_diffs.push(serde_json::json!({ "id": id, "file": rel, "diff": diff }));
        }
    }

    if json_out {
        println!("{}", serde_json::to_string_pretty(&all_diffs)?);
        return Ok(ExitCode::SUCCESS);
    }
    if all_diffs.is_empty() {
        println!("No local dotfile modifications detected.");
        return Ok(ExitCode::SUCCESS);
    }
    for item in all_diffs {
        if let Some(d) = item.get("diff").and_then(|v| v.as_str()) {
            print!("{d}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_remove(id: &str, dry_run: bool, yes: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let mut lock = Lockfile::load(&paths)?;
    let Some(entry) = lock.entries.get(id).cloned() else {
        eprintln!("Configuration '{id}' is not installed.");
        return Ok(ExitCode::FAILURE);
    };
    if dry_run {
        println!(
            "[dry-run] Would roll back {} (tx {}) and remove from lockfile.",
            id, entry.last_tx
        );
        return Ok(ExitCode::SUCCESS);
    }
    if !confirm_prompt(&format!("Remove {id} and restore backed-up files?"), yes) {
        println!("Cancelled. Nothing was changed.");
        return Ok(ExitCode::SUCCESS);
    }
    let restored = rollback_transaction(&paths, &entry.last_tx)?;
    lock.entries.remove(id);
    lock.save(&paths)?;
    println!("Removed {id} ({restored} path(s) restored).");
    Ok(ExitCode::SUCCESS)
}

fn run_history(filter_id: Option<&str>, json_out: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let tx_dir = paths.tx_dir();
    let mut txs: Vec<TransactionLog> = Vec::new();
    if tx_dir.is_dir() {
        for entry in fs::read_dir(&tx_dir)? {
            let p = entry?.path();
            if p.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Ok(tx) = serde_json::from_slice::<TransactionLog>(&fs::read(&p)?) {
                    if filter_id.is_none_or(|f| tx.entry == f) {
                        txs.push(tx);
                    }
                }
            }
        }
    }
    txs.sort_by(|a, b| b.id.cmp(&a.id));

    if json_out {
        println!("{}", serde_json::to_string_pretty(&txs)?);
    } else if txs.is_empty() {
        println!("No transactions recorded in {}.", tx_dir.display());
    } else {
        for tx in txs {
            println!(
                "{}  {:?}  {}  ({} file ops)",
                tx.id,
                tx.status,
                tx.entry,
                tx.operations.len()
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_rollback(
    tx_id: Option<String>,
    recover: bool,
    dry_run: bool,
    yes: bool,
) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };

    if recover {
        let incomplete = find_incomplete_transactions(&paths)?;
        if incomplete.is_empty() {
            println!("No interrupted transactions found.");
            return Ok(ExitCode::SUCCESS);
        }
        for tx in incomplete {
            if dry_run {
                println!(
                    "[dry-run] Would recover interrupted transaction {} ({})",
                    tx.id, tx.entry
                );
            } else {
                let restored = rollback_transaction(&paths, &tx.id)?;
                println!(
                    "Recovered interrupted transaction {} ({restored} path(s) restored).",
                    tx.id
                );
            }
        }
        return Ok(ExitCode::SUCCESS);
    }

    let resolved_id = match tx_id {
        Some(id) => id,
        None => {
            let tx_dir = paths.tx_dir();
            let mut ids: Vec<String> = fs::read_dir(&tx_dir)
                .ok()
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .filter_map(|e| {
                    e.path()
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(ToString::to_string)
                })
                .collect();
            ids.sort();
            match ids.pop() {
                Some(latest) => latest,
                None => {
                    eprintln!("No transactions found to roll back.");
                    return Ok(ExitCode::FAILURE);
                }
            }
        }
    };

    if dry_run {
        println!("[dry-run] Would roll back transaction {resolved_id}");
        return Ok(ExitCode::SUCCESS);
    }

    if !confirm_prompt(&format!("Roll back transaction {resolved_id} and restore backed-up files?"), yes) {
        println!("Cancelled. Nothing was changed.");
        return Ok(ExitCode::SUCCESS);
    }

    let restored = rollback_transaction(&paths, &resolved_id)?;
    println!("Rolled back transaction {resolved_id} ({restored} path(s) restored).");
    Ok(ExitCode::SUCCESS)
}

fn run_update(
    registry_url: &str,
    target_id: Option<&str>,
    all: bool,
    dry_run: bool,
    force: bool,
    yes: bool,
    json_out: bool,
) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let lock = Lockfile::load(&paths)?;
    let ids: Vec<String> = if let Some(id) = target_id {
        if !lock.entries.contains_key(id) {
            eprintln!("Configuration '{id}' is not installed.");
            return Ok(ExitCode::FAILURE);
        }
        vec![id.to_string()]
    } else if all || lock.entries.len() == 1 {
        lock.entries.keys().cloned().collect()
    } else if lock.entries.is_empty() {
        println!("No configurations installed.");
        return Ok(ExitCode::SUCCESS);
    } else {
        eprintln!("Multiple configurations installed. Pass an <id> or --all.");
        return Ok(ExitCode::from(2));
    };

    let client = RegistryClient::new(registry_url, &paths);
    let loaded = match client.fetch_index_with_taps(&paths, false) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    if let Some(notice) = &loaded.offline_notice {
        if !json_out {
            eprintln!("! {notice}");
        }
    }
    let index = loaded.index;

    for id in ids {
        let locked = &lock.entries[&id];
        let Some(remote) = index.entries.iter().find(|e| e.id == id) else {
            eprintln!("  ! {id}: no longer present in registry");
            continue;
        };
        if remote.source.git_ref == locked.git_ref {
            if !json_out {
                println!(
                    "  = {id}: already up to date ({})",
                    &locked.git_ref[..locked.git_ref.len().min(7)]
                );
            }
            continue;
        }
        if !json_out {
            println!(
                "  ^ {id}: {} -> {}",
                &locked.git_ref[..locked.git_ref.len().min(7)],
                &remote.source.git_ref[..remote.source.git_ref.len().min(7)]
            );
        }
        let use_link = locked.strategy == DeployStrategy::Symlink;
        let code = run_install(
            registry_url,
            &id,
            InstallFlags {
                dry_run,
                force,
                yes,
                link: use_link,
                skip_packages: true,
                json_out,
                ..Default::default()
            },
        )?;
        if code != ExitCode::SUCCESS {
            return Ok(code);
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_switch(
    registry_url: &str,
    target_id: &str,
    dry_run: bool,
    yes: bool,
    json_out: bool,
) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let client = RegistryClient::new(registry_url, &paths);
    let loaded = match client.fetch_index_with_taps(&paths, false) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    if let Some(notice) = &loaded.offline_notice {
        if !json_out {
            eprintln!("! {notice}");
        }
    }
    let index = loaded.index;
    let Some(target_meta) = index.entries.iter().find(|e| e.id.eq_ignore_ascii_case(target_id)) else {
        eprintln!("Configuration '{target_id}' not found in registry.");
        return Ok(ExitCode::FAILURE);
    };

    let lock = Lockfile::load(&paths)?;
    let same_slot: Vec<String> = lock
        .entries
        .keys()
        .filter(|installed_id| {
            *installed_id != &target_meta.id
                && index.entries.iter().any(|e| {
                    e.id == **installed_id
                        && e.category == target_meta.category
                        && (e.wm == target_meta.wm || target_meta.wm == "any")
                })
        })
        .cloned()
        .collect();

    if !json_out && !same_slot.is_empty() {
        println!(
            "Switching {} ({}): rolling back active setup(s): {}",
            target_meta.category,
            target_meta.wm,
            same_slot.join(", ")
        );
    }

    for active_id in &same_slot {
        let code = run_remove(active_id, dry_run, yes)?;
        if code != ExitCode::SUCCESS {
            return Ok(code);
        }
    }

    run_install(
        registry_url,
        &target_meta.id,
        InstallFlags {
            dry_run,
            force: true,
            yes,
            link: true,
            skip_packages: true,
            json_out,
            ..Default::default()
        },
    )
}

fn run_tap(action: TapAction, json_out: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let mut reg = TapRegistry::load(&paths)?;
    match action {
        TapAction::Add { repo } => {
            let entry = reg.add(&repo)?;
            reg.save(&paths)?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&entry)?);
            } else {
                println!("Added tap '{}' ({})", entry.name, entry.url);
            }
        }
        TapAction::Remove { repo } => {
            let removed = reg.remove(&repo)?;
            reg.save(&paths)?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&removed)?);
            } else {
                println!("Removed tap '{}'", removed.name);
            }
        }
        TapAction::List => {
            if json_out {
                println!("{}", serde_json::to_string_pretty(&reg.taps)?);
            } else if reg.taps.is_empty() {
                println!("No custom taps registered (default: https://0xtsoa.dev).");
            } else {
                for t in &reg.taps {
                    println!("{:<32} {}", t.name, t.url);
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_bundle(registry_url: &str, action: BundleAction, json_out: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    match action {
        BundleAction::Export => {
            let lock = Lockfile::load(&paths)?;
            print!("{}", lock.export_bundle()?);
            Ok(ExitCode::SUCCESS)
        }
        BundleAction::Apply {
            file,
            dry_run,
            yes,
            link,
            force,
        } => {
            let raw = fs::read_to_string(&file)?;
            let bundle = parse_bundle(&raw)?;
            for item in bundle.entries {
                let use_link = link || item.strategy == DeployStrategy::Symlink;
                let code = run_install(
                    registry_url,
                    &item.id,
                    InstallFlags {
                        dry_run,
                        force,
                        yes,
                        link: use_link,
                        ref_override: Some(item.git_ref),
                        json_out,
                        ..Default::default()
                    },
                )?;
                if code != ExitCode::SUCCESS {
                    return Ok(code);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn utc_today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // Civil date from Unix days (Howard Hinnant algorithm, zero external crate needed)
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn run_login(with_token: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };

    let token = if with_token {
        let mut buf = String::new();
        io::stdin().read_line(&mut buf)?;
        let tok = buf.trim().to_string();
        if tok.is_empty() {
            eprintln!("No token received on stdin.");
            return Ok(ExitCode::from(4));
        }
        tok
    } else {
        let client_id = match std::env::var("ZEROTSOA_GITHUB_CLIENT_ID") {
            Ok(v) if !v.trim().is_empty() => v,
            _ => {
                eprintln!("{}", GithubError::MissingClientId);
                return Ok(ExitCode::from(4));
            }
        };
        let device = request_device_code(&client_id)?;
        println!(
            "Open {} and enter code: {}",
            device.verification_uri, device.user_code
        );
        println!("Waiting for GitHub authorization...");
        poll_device_token(&client_id, &device)?
    };

    let client = GithubClient::new(token.clone());
    let user = client.whoami()?;
    save_token(&paths, &token, Some(user.login.clone()))?;
    println!(
        "Authenticated as @{} (saved with 0600 permissions to {}).",
        user.login,
        paths.credentials_file().display()
    );
    Ok(ExitCode::SUCCESS)
}

fn run_logout() -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    if clear_token(&paths)? {
        println!("Removed stored GitHub credentials.");
    } else {
        println!("No stored GitHub credentials found.");
    }
    Ok(ExitCode::SUCCESS)
}

fn run_whoami(json_out: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let Some(token) = resolve_token(&paths) else {
        eprintln!("{}", GithubError::NotAuthenticated);
        return Ok(ExitCode::from(4));
    };
    let user = GithubClient::new(token).whoami()?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&user)?);
    } else {
        println!("@{}", user.login);
    }
    Ok(ExitCode::SUCCESS)
}

#[allow(clippy::too_many_arguments)]
fn run_publish(
    path: &Path,
    repo_override: Option<&str>,
    name: Option<String>,
    summary: Option<String>,
    style: String,
    distros: Vec<String>,
    save_manifest: bool,
    bump: bool,
    dry_run: bool,
    via_issue: bool,
    yes: bool,
    json_out: bool,
) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };

    let discovered = discover_repo(path, repo_override)?;
    let manifest_path = discovered.repo_root.join(".0xtsoa.json");

    let (slug, cfg) = if bump && manifest_path.is_file() {
        let updated = bump_manifest(&manifest_path, &discovered)?;
        let s = slugify(&discovered.repo_name);
        (s, updated)
    } else {
        build_config_draft(
            &discovered,
            name,
            summary,
            distros,
            style,
            &utc_today(),
        )?
    };

    // Local CI-parity validation BEFORE touching GitHub
    let schema_errors = validate_config(&cfg, Some(&cfg.author.github));
    let lint_issues = lint_install_steps(&cfg);
    let lint_errors: Vec<_> = lint_issues
        .iter()
        .filter(|i| i.severity == LintSeverity::Error)
        .collect();

    if !schema_errors.is_empty() || !lint_errors.is_empty() {
        for err in &schema_errors {
            eprintln!("  x [schema] {err}");
        }
        for issue in &lint_errors {
            eprintln!("  x [{}] {}: {}", issue.rule, issue.step, issue.message);
        }
        return Ok(ExitCode::FAILURE);
    }

    if save_manifest {
        let body = format!("{}\n", serde_json::to_string_pretty(&cfg)?);
        atomic_write_bytes(&manifest_path, body.as_bytes(), 0o644)?;
        if !json_out {
            println!("Saved repeatable manifest to {}", manifest_path.display());
        }
    }

    let target_file = format!("configs/{}/{slug}.json", cfg.author.github);
    if dry_run {
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "dryRun": true,
                    "targetBranch": "dev",
                    "filePath": target_file,
                    "config": cfg
                }))?
            );
        } else {
            println!("[dry-run] Validated entry -> {target_file} (PR base: dev)");
            println!("{}", serde_json::to_string_pretty(&cfg)?);
        }
        return Ok(ExitCode::SUCCESS);
    }

    let Some(token) = resolve_token(&paths) else {
        eprintln!("{}", GithubError::NotAuthenticated);
        return Ok(ExitCode::from(4));
    };

    let upstream_owner =
        std::env::var("REPO_OWNER").unwrap_or_else(|_| DEFAULT_UPSTREAM_OWNER.to_string());
    let upstream_repo =
        std::env::var("REPO_NAME").unwrap_or_else(|_| DEFAULT_UPSTREAM_REPO.to_string());

    if !confirm_prompt(
        &format!(
            "Publish {} ({target_file}) to {upstream_owner}/{upstream_repo} (base: dev)?",
            cfg.name
        ),
        yes,
    ) {
        println!("Cancelled. Nothing was submitted.");
        return Ok(ExitCode::SUCCESS);
    }

    let gh = GithubClient::new(token);
    if via_issue {
        let (number, url) = gh.open_submission_issue(&upstream_owner, &upstream_repo, &slug, &cfg)?;
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": true,
                    "viaIssue": true,
                    "issueNumber": number,
                    "url": url
                }))?
            );
        } else {
            println!("Opened submission issue #{number}: {url}");
        }
    } else {
        let pr = gh.open_registry_pr(&upstream_owner, &upstream_repo, &slug, &cfg)?;
        if json_out {
            println!("{}", serde_json::to_string_pretty(&pr)?);
        } else {
            println!(
                "Opened PR #{} against {}: {} ({})",
                pr.number, pr.base, pr.url, pr.file_path
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_filter(
    registry_url: &str,
    filter: SearchFilter,
    only_compatible: bool,
    offline: bool,
    json_out: bool,
) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let host = detect_host_profile();
    let client = RegistryClient::new(registry_url, &paths);
    let loaded = match client.fetch_index_with_taps(&paths, offline) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    if let Some(notice) = &loaded.offline_notice {
        if !json_out {
            eprintln!("! {notice}");
        }
    }
    let index = loaded.index;
    let mut hits = search_entries(&index, &filter);
    if only_compatible {
        hits.retain(|e| evaluate_index_entry(&host, e).level.is_usable());
    }

    if json_out {
        println!("{}", serde_json::to_string_pretty(&hits)?);
        return Ok(ExitCode::SUCCESS);
    }

    if hits.is_empty() {
        println!("No matching configurations found.");
        return Ok(ExitCode::SUCCESS);
    }

    println!("OS: {}", host.os_version_label());
    println!("{}\n", host.description_line());
    println!(
        "{:<4} {:<30} | {:<12} | {:<10} | DESCRIPTION",
        " ", "NAME", "TYPE", "START DATE"
    );
    for e in &hits {
        let name = if e.name.len() > 28 {
            format!("{}...", &e.name[..25])
        } else {
            e.name.clone()
        };
        let desc = if e.summary.len() > 54 {
            format!("{}...", &e.summary[..51])
        } else {
            e.summary.clone()
        };
        println!(
            "[ ]  {:<30} | {:<12} | {:<10} | {}",
            name, e.category, e.updated_at, desc
        );
    }
    println!(
        "\n{} setup(s){}.",
        hits.len(),
        if only_compatible {
            format!(" compatible with {}", host.os_version_label())
        } else {
            String::new()
        }
    );
    Ok(ExitCode::SUCCESS)
}

fn run_uninstall(id: Option<&str>, all: bool, dry_run: bool, yes: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let lock = Lockfile::load(&paths)?;
    if lock.entries.is_empty() {
        println!("No ricing setups are currently installed via zerotsoa.");
        return Ok(ExitCode::SUCCESS);
    }

    if let Some(target) = id {
        return run_remove(target, dry_run, yes);
    }

    let installed_ids: Vec<String> = lock.entries.keys().cloned().collect();
    if all {
        println!("Installed setups to uninstall ({}):", installed_ids.len());
        for entry_id in &installed_ids {
            println!("  - {entry_id}");
        }
        if dry_run {
            println!("\nDry run: nothing was changed.");
            return Ok(ExitCode::SUCCESS);
        }
        if !confirm_prompt(
            &format!("Uninstall ALL {} installed setup(s) and restore prior files?", installed_ids.len()),
            yes,
        ) {
            println!("Cancelled. Nothing was changed.");
            return Ok(ExitCode::SUCCESS);
        }
        for entry_id in &installed_ids {
            let code = run_remove(entry_id, false, true)?;
            if code != ExitCode::SUCCESS {
                return Ok(code);
            }
        }
        println!("Uninstalled all {} setup(s).", installed_ids.len());
        return Ok(ExitCode::SUCCESS);
    }

    // One-by-one interactive uninstaller
    println!("Interactive uninstall ({} installed setup(s)):", installed_ids.len());
    for entry_id in &installed_ids {
        if dry_run {
            println!("  [dry-run] Would prompt to uninstall {entry_id}");
            continue;
        }
        print!("  Uninstall '{entry_id}'? [y]es / [n]o / [q]uit: ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            break;
        }
        match line.trim().to_ascii_lowercase().as_str() {
            "y" | "yes" => {
                let code = run_remove(entry_id, false, true)?;
                if code != ExitCode::SUCCESS {
                    return Ok(code);
                }
            }
            "q" | "quit" => {
                println!("Stopped.");
                break;
            }
            _ => {
                println!("  Kept {entry_id}.");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_compat(
    registry_url: &str,
    id: Option<&str>,
    distro_override: Option<&str>,
    only_compatible: bool,
    offline: bool,
    json_out: bool,
) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let host = match distro_override {
        Some(d) => HostProfile::simulated(d, &detect_host_profile().display_server),
        None => detect_host_profile(),
    };
    let client = RegistryClient::new(registry_url, &paths);
    let loaded = match client.fetch_index_with_taps(&paths, offline) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    if let Some(notice) = &loaded.offline_notice {
        if !json_out {
            eprintln!("! {notice}");
        }
    }
    if !json_out {
        for w in &loaded.tap_warnings {
            eprintln!("! {w}");
        }
    }
    let pkg_map = client.fetch_packages(offline).ok();

    if let Some(target) = id {
        let Some(meta) = loaded
            .index
            .entries
            .iter()
            .find(|e| e.id.eq_ignore_ascii_case(target))
            .cloned()
        else {
            eprintln!("Configuration '{target}' not found in registry.");
            return Ok(ExitCode::FAILURE);
        };
        let origin_client = loaded.client_for(&meta.id, registry_url, &paths);
        let cfg = origin_client.fetch_config_verified(&meta.id, Some(&meta.config_sha256), offline)?;
        let report = evaluate_full_config(&host, &meta.id, &cfg, pkg_map.as_ref());

        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "host": host,
                    "report": report
                }))?
            );
            return Ok(ExitCode::SUCCESS);
        }

        println!("OS: {}", host.os_version_label());
        println!("{}\n", host.description_line());
        println!("Setup:  {} ({})", cfg.name, meta.id);
        println!("Status: {}", report.level.label());
        println!("Repo:   {}", cfg.source.repo);
        println!("\nCompatibility checks:");
        for r in &report.reasons {
            println!("  - {r}");
        }
        return Ok(if report.level == CompatLevel::Incompatible {
            ExitCode::from(3)
        } else {
            ExitCode::SUCCESS
        });
    }

    let mut reports = Vec::new();
    for entry in &loaded.index.entries {
        let r = evaluate_index_entry(&host, entry);
        if !only_compatible || r.level.is_usable() {
            reports.push((entry, r));
        }
    }

    let compat_count = reports
        .iter()
        .filter(|(_, r)| r.level == CompatLevel::Compatible)
        .count();
    let partial_count = reports
        .iter()
        .filter(|(_, r)| r.level == CompatLevel::Partial)
        .count();
    let incompat_count = reports
        .iter()
        .filter(|(_, r)| r.level == CompatLevel::Incompatible)
        .count();

    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "host": host,
                "counts": {
                    "compatible": compat_count,
                    "partial": partial_count,
                    "incompatible": incompat_count
                },
                "reports": reports.iter().map(|(_, r)| r).collect::<Vec<_>>()
            }))?
        );
        return Ok(ExitCode::SUCCESS);
    }

    println!("OS: {}", host.os_version_label());
    println!("{}\n", host.description_line());
    println!(
        "Compatibility summary ({} entries): {} compatible · {} partial · {} incompatible\n",
        reports.len(),
        compat_count,
        partial_count,
        incompat_count
    );
    println!("{:<12} {:<34} {:<12} REASON", "STATUS", "ID", "TYPE");
    for (entry, r) in reports.iter().take(40) {
        let reason = r.reasons.first().map(String::as_str).unwrap_or("");
        println!(
            "{:<12} {:<34} {:<12} {}",
            r.level.label(),
            entry.id,
            entry.category,
            reason
        );
    }
    if reports.len() > 40 {
        println!("\n... and {} more (use `zerotsoa filter --compatible` or `--json`).", reports.len() - 40);
    }
    Ok(ExitCode::SUCCESS)
}

fn run_registry_script(script_rel: &str, args: &[String]) -> Result<ExitCode> {
    let script_path = PathBuf::from(script_rel);
    if !script_path.is_file() {
        eprintln!(
            "Error: '{script_rel}' not found in current directory. Run `zerotsoa registry` from the root of a 0xTsoa repository checkout."
        );
        return Ok(ExitCode::FAILURE);
    }
    let status = std::process::Command::new("npx")
        .arg("tsx")
        .arg(script_rel)
        .args(args)
        .status();
    match status {
        Ok(s) if s.success() => Ok(ExitCode::SUCCESS),
        Ok(s) => Ok(ExitCode::from(s.code().unwrap_or(1) as u8)),
        Err(e) => {
            eprintln!("Error: failed to invoke `npx tsx {script_rel}`: {e}");
            eprintln!("  Hint: ensure Node.js / npm dependencies are installed (`npm ci`).");
            Ok(ExitCode::FAILURE)
        }
    }
}

fn run_registry_schema(check: bool) -> Result<ExitCode> {
    if !check {
        return run_registry_script("scripts/generate-schema.ts", &[]);
    }
    let schema_file = PathBuf::from("schema/config.schema.json");
    if !schema_file.is_file() {
        eprintln!("Error: schema/config.schema.json does not exist. Run `zerotsoa registry schema` to generate it.");
        return Ok(ExitCode::FAILURE);
    }
    let status = std::process::Command::new("npx")
        .args([
            "tsx",
            "-e",
            "import fs from 'node:fs'; import { buildJsonSchema, serialize, SCHEMA_PATH } from './scripts/generate-schema'; const expected = serialize(buildJsonSchema()); const actual = fs.readFileSync(SCHEMA_PATH, 'utf-8'); if (expected !== actual) { console.error('Schema drift detected: run `zerotsoa registry schema`.'); process.exit(1); } console.log('✓ schema/config.schema.json is up to date.');",
        ])
        .status();
    match status {
        Ok(s) if s.success() => Ok(ExitCode::SUCCESS),
        Ok(s) => Ok(ExitCode::from(s.code().unwrap_or(1) as u8)),
        Err(e) => {
            eprintln!("Error: failed to verify schema with `npx tsx`: {e}");
            Ok(ExitCode::FAILURE)
        }
    }
}

fn run_compat_bot(only: &[PathBuf], markdown: bool, json_out: bool) -> Result<ExitCode> {
    let configs_dir = PathBuf::from("configs");
    let targets: Vec<PathBuf> = if !only.is_empty() {
        only.to_vec()
    } else if configs_dir.is_dir() {
        collect_config_files(&configs_dir)
    } else {
        Vec::new()
    };

    let pkg_map: Option<PackageMap> = fs::read_to_string("registry/packages.json")
        .ok()
        .and_then(|raw| serde_json::from_str::<PackageMap>(&raw).ok());

    let mut audits = Vec::new();
    for file in &targets {
        let raw = match fs::read_to_string(file) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("  x {}: cannot read file: {e}", file.display());
                continue;
            }
        };
        let cfg: ConfigData = match serde_json::from_str(&raw) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("  x {}: invalid JSON/schema: {e}", file.display());
                continue;
            }
        };
        let id = id_from_path(file)
            .map(|p| p.id)
            .unwrap_or_else(|| file.display().to_string());
        audits.push(audit_config_matrix(&id, &cfg, pkg_map.as_ref()));
    }

    if json_out {
        println!("{}", serde_json::to_string_pretty(&audits)?);
    } else if markdown {
        print!("{}", render_compat_bot_markdown(&audits));
    } else {
        println!(
            "Compatibility Bot audited {} setup(s) across arch, fedora, ubuntu, debian, nixos, void:",
            audits.len()
        );
        for a in &audits {
            let cells: Vec<String> = a
                .matrix
                .iter()
                .map(|c| format!("{}={}", c.distro, c.level.label()))
                .collect();
            println!("  {:<34} [{}] {}", a.id, a.display_server, cells.join(", "));
            for w in &a.warnings {
                println!("    ! {w}");
            }
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn run_ui(registry_url: &str, show_all: bool, offline: bool) -> Result<ExitCode> {
    if !io::stdout().is_terminal() {
        eprintln!("`zerotsoa ui` requires an interactive terminal (use `zerotsoa search --plain` or `zerotsoa filter` in scripts).");
        return Ok(ExitCode::from(2));
    }
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
    let host = detect_host_profile();
    let client = RegistryClient::new(registry_url, &paths);
    let loaded = match client.fetch_index_with_taps(&paths, offline) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Error: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };

    loop {
        let lock = Lockfile::load(&paths)?;
        let action = tui::run_guided_tui(
            loaded.index.clone(),
            host.clone(),
            paths.clone(),
            lock,
            loaded.offline_notice.clone(),
            !show_all,
        )?;
        match action {
            tui::TuiAction::Quit => return Ok(ExitCode::SUCCESS),
            tui::TuiAction::Install { id, dry_run, link } => {
                let _ = run_install(
                    registry_url,
                    &id,
                    InstallFlags {
                        dry_run,
                        link,
                        offline,
                        ..Default::default()
                    },
                )?;
            }
            tui::TuiAction::UninstallOne(id) => {
                let _ = run_uninstall(Some(&id), false, false, false)?;
            }
            tui::TuiAction::UninstallAll => {
                let _ = run_uninstall(None, true, false, false)?;
            }
        }

        print!("\nPress Enter to return to 0xTsoa TUI (or type 'q' + Enter to quit): ");
        let _ = io::stdout().flush();
        let mut buf = String::new();
        if io::stdin().read_line(&mut buf).is_err() {
            return Ok(ExitCode::SUCCESS);
        }
        if matches!(buf.trim().to_ascii_lowercase().as_str(), "q" | "quit") {
            return Ok(ExitCode::SUCCESS);
        }
    }
}

fn main() -> Result<ExitCode> {
    let cli = Cli::parse();
    let effective_no_color = cli.no_color || std::env::var_os("NO_COLOR").is_some();

    let suppress_banner = cli.json
        || cli.quiet
        || matches!(
            cli.command,
            Some(
                Commands::Completions { .. }
                    | Commands::Banner
                    | Commands::Bundle {
                        action: BundleAction::Export
                    }
                    | Commands::Registry {
                        action: RegistryAction::CompatBot { markdown: true, .. }
                    }
            )
        );
    if !suppress_banner && io::stdout().is_terminal() {
        let _ = banner::play_launch_animation(effective_no_color, cli.no_anim);
    }

    let Some(command) = cli.command else {
        if io::stdout().is_terminal() {
            return run_ui(&cli.registry, false, false);
        }
        println!("Run `zerotsoa --help` for commands, or launch `zerotsoa` in an interactive terminal.");
        return Ok(ExitCode::SUCCESS);
    };

    match command {
        Commands::Ui { all, offline } => run_ui(&cli.registry, all, offline),

        Commands::Search {
            query,
            wm,
            distro,
            style,
            category,
            sort,
            all,
            plain,
            offline,
        } => {
            let joined = query.join(" ").trim().to_string();
            run_search(
                &cli.registry,
                SearchFilter {
                    query: (!joined.is_empty()).then_some(joined),
                    wm,
                    distro,
                    style,
                    category,
                    sort: sort.into(),
                },
                all,
                plain,
                offline,
                cli.json,
            )
        }

        Commands::Info {
            id,
            readme,
            steps,
            offline,
        } => run_info(&cli.registry, &id, readme, steps, offline, cli.json),

        Commands::Filter {
            wm,
            category,
            distro,
            style,
            compatible,
            sort,
            offline,
        } => run_filter(
            &cli.registry,
            SearchFilter {
                query: None,
                wm,
                distro,
                style,
                category,
                sort: sort.into(),
            },
            compatible,
            offline,
            cli.json,
        ),

        Commands::Add {
            id,
            dry_run,
            force,
            yes,
            link,
            skip_packages,
            git_ref,
            offline,
        } => run_install(
            &cli.registry,
            &id,
            InstallFlags {
                dry_run,
                force,
                yes,
                link,
                skip_packages,
                ref_override: git_ref,
                offline,
                json_out: cli.json,
                ..Default::default()
            },
        ),

        Commands::Install {
            id,
            dry_run,
            force,
            yes,
            link,
            skip_packages,
            git_ref,
            sandbox_preview,
            offline,
        } => run_install(
            &cli.registry,
            &id,
            InstallFlags {
                dry_run,
                force,
                yes,
                link,
                skip_packages,
                ref_override: git_ref,
                sandbox_preview,
                offline,
                json_out: cli.json,
            },
        ),

        Commands::Update {
            id,
            all,
            dry_run,
            force,
            yes,
        } => run_update(&cli.registry, id.as_deref(), all, dry_run, force, yes, cli.json),

        Commands::Remove { id, dry_run, yes } => run_remove(&id, dry_run, yes),

        Commands::Uninstall {
            id,
            all,
            dry_run,
            yes,
        } => run_uninstall(id.as_deref(), all, dry_run, yes),

        Commands::Installed => run_status(cli.json),

        Commands::Compat {
            id,
            distro,
            only_compatible,
            offline,
        } => run_compat(
            &cli.registry,
            id.as_deref(),
            distro.as_deref(),
            only_compatible,
            offline,
            cli.json,
        ),

        Commands::Switch { id, dry_run, yes } => {
            run_switch(&cli.registry, &id, dry_run, yes, cli.json)
        }

        Commands::Status => run_status(cli.json),

        Commands::Diff { id } => run_diff(id.as_deref(), cli.json),

        Commands::History { id } => run_history(id.as_deref(), cli.json),

        Commands::Rollback {
            tx_id,
            recover,
            dry_run,
            yes,
        } => run_rollback(tx_id, recover, dry_run, yes),

        Commands::Bundle { action } => run_bundle(&cli.registry, action, cli.json),

        Commands::Tap { action } => run_tap(action, cli.json),

        Commands::Login { with_token } => run_login(with_token),

        Commands::Logout => run_logout(),

        Commands::Whoami => run_whoami(cli.json),

        Commands::Publish {
            path,
            repo,
            name,
            summary,
            style,
            distros,
            save_manifest,
            bump,
            dry_run,
            via_issue,
            yes,
        } => run_publish(
            &path,
            repo.as_deref(),
            name,
            summary,
            style,
            distros,
            save_manifest,
            bump,
            dry_run,
            via_issue,
            yes,
            cli.json,
        ),

        Commands::Validate {
            scripts,
            network,
            only,
        }
        | Commands::Registry {
            action:
                RegistryAction::Validate {
                    scripts,
                    network,
                    only,
                },
        } => run_validate(&only, scripts, network, cli.json, cli.quiet),

        Commands::Registry {
            action: RegistryAction::CompatBot { markdown, only },
        } => run_compat_bot(&only, markdown, cli.json),

        Commands::Registry {
            action: RegistryAction::Schema { check },
        } => run_registry_schema(check),

        Commands::Registry {
            action:
                RegistryAction::IssueToConfig {
                    issue_body_file,
                    github_author,
                    issue_number,
                },
        } => {
            let mut args = vec![
                issue_body_file.to_string_lossy().into_owned(),
                github_author,
            ];
            if let Some(n) = issue_number {
                args.push(n.to_string());
            }
            run_registry_script("scripts/issue-to-config.ts", &args)
        }

        Commands::Registry {
            action:
                RegistryAction::ClaimEntry {
                    issue_body_file,
                    issue_opener,
                    issue_number,
                },
        } => run_registry_script(
            "scripts/claim-entry.ts",
            &[
                issue_body_file.to_string_lossy().into_owned(),
                issue_opener,
                issue_number.to_string(),
            ],
        ),

        Commands::Registry {
            action:
                RegistryAction::EntryChange {
                    issue_body_file,
                    issue_opener,
                },
        } => run_registry_script(
            "scripts/entry-change.ts",
            &[
                issue_body_file.to_string_lossy().into_owned(),
                issue_opener,
            ],
        ),

        Commands::Registry {
            action: RegistryAction::SyncUpstream { dry_run, only },
        } => {
            let mut args = Vec::new();
            if dry_run {
                args.push("--dry-run".to_string());
            }
            if !only.is_empty() {
                args.push("--only".to_string());
                args.extend(only);
            }
            run_registry_script("scripts/sync-upstream.ts", &args)
        }

        Commands::Registry {
            action: RegistryAction::Votes,
        } => run_registry_script("scripts/fetch-votes.ts", &[]),

        Commands::Registry {
            action: RegistryAction::VoteIssues { dry_run },
        } => {
            let args = if dry_run {
                vec!["--dry-run".to_string()]
            } else {
                Vec::new()
            };
            run_registry_script("scripts/ensure-vote-issues.ts", &args)
        }

        Commands::Registry {
            action: RegistryAction::CheckLive,
        } => run_registry_script("scripts/check-live.ts", &[]),

        Commands::Registry {
            action:
                RegistryAction::Indexnow {
                    changed_since,
                    dry_run,
                },
        } => {
            let mut args = Vec::new();
            if let Some(sha) = changed_since {
                args.push("--changed-since".to_string());
                args.push(sha);
            }
            if dry_run {
                args.push("--dry-run".to_string());
            }
            run_registry_script("scripts/indexnow.ts", &args)
        }

        Commands::Registry {
            action:
                RegistryAction::Outreach {
                    github,
                    sent,
                    batch_size,
                },
        } => {
            let mut args = vec![
                "--sent".to_string(),
                sent.to_string_lossy().into_owned(),
                "--batch-size".to_string(),
                batch_size.to_string(),
            ];
            if github {
                args.push("--github".to_string());
            }
            run_registry_script("scripts/outreach.ts", &args)
        }

        Commands::Completions { shell } => {
            let mut cmd = Cli::command();
            let s = match shell {
                CompletionShell::Bash => Shell::Bash,
                CompletionShell::Zsh => Shell::Zsh,
                CompletionShell::Fish => Shell::Fish,
                CompletionShell::Elvish => Shell::Elvish,
            };
            generate(s, &mut cmd, "zerotsoa", &mut std::io::stdout());
            Ok(ExitCode::SUCCESS)
        }

        Commands::Banner => {
            banner::play_launch_animation(effective_no_color, cli.no_anim)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}
