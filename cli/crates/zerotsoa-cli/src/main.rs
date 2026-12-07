use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{Shell, generate};
use walkdir::WalkDir;
use zerotsoa_core::deploy::{TransactionLog, rollback_transaction};
use zerotsoa_core::lint::{LintSeverity, lint_install_steps};
use zerotsoa_core::paths::ZeroTsoaPaths;
use zerotsoa_core::schema::{ConfigData, id_from_path, is_valid_slug, validate_config};

#[derive(Debug, Parser)]
#[command(
    name = "zerotsoa",
    version,
    about = "Reproducible Linux desktop configuration manager for 0xTsoa (https://0xtsoa.dev)"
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

    /// Override registry origin URL
    #[arg(long, global = true, env = "SITE_URL", default_value = "https://0xtsoa.dev")]
    registry: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Search indexed desktop configurations
    Search {
        query: Option<String>,
        #[arg(long)]
        wm: Option<String>,
        #[arg(long)]
        distro: Option<String>,
        #[arg(long)]
        style: Option<String>,
        #[arg(long)]
        category: Option<String>,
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

    /// Remove an installed configuration and restore prior files
    Remove {
        id: String,
        #[arg(short = 'n', long)]
        dry_run: bool,
        #[arg(short = 'y', long, env = "OXTSOA_YES")]
        yes: bool,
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

fn run_validate(only: &[PathBuf], json_out: bool, quiet: bool) -> Result<ExitCode> {
    let configs_dir = PathBuf::from("configs");
    let all_files = if configs_dir.is_dir() {
        collect_config_files(&configs_dir)
    } else {
        Vec::new()
    };

    let mut errors = 0usize;
    let mut warnings = 0usize;

    // Case-insensitive ID collision check across all configs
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

fn run_rollback(tx_id: Option<String>, dry_run: bool) -> Result<ExitCode> {
    let Some(paths) = ZeroTsoaPaths::from_env() else {
        eprintln!("HOME is not set.");
        return Ok(ExitCode::FAILURE);
    };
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

    let restored = rollback_transaction(&paths, &resolved_id)?;
    println!("Rolled back transaction {resolved_id} ({restored} path(s) restored).");
    Ok(ExitCode::SUCCESS)
}

fn main() -> Result<ExitCode> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Validate { only, .. }
        | Commands::Registry {
            action: RegistryAction::Validate { only, .. },
        } => run_validate(&only, cli.json, cli.quiet),

        Commands::History { id } => run_history(id.as_deref(), cli.json),

        Commands::Rollback { tx_id, dry_run, .. } => run_rollback(tx_id, dry_run),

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

        _ => {
            eprintln!(
                "Command is registered in the zerotsoa CLI surface and scheduled for Phase 2–3 implementation (see docs/CLI-SPEC.md)."
            );
            Ok(ExitCode::from(2))
        }
    }
}
