# `zerotsoa` CLI Specification

`zerotsoa` is the official pure-Rust command-line interface for **0xTsoa** (`https://0xtsoa.dev`). It turns the Git-backed static registry into a reproducible package manager for Linux desktop configurations—bridging Nix-grade pinning and rollback with Homebrew/Cargo usability—while unifying registry validation and maintenance commands under one static binary.

Related specifications:
- [Safe Dotfile Deployment](./SAFE-DEPLOYMENT.md) — path jail, BLAKE3 CAS snapshots, WAL, atomic `rename(2)`, copy vs `--link`, and 3-tier execution
- [Auto-PR Generator (`zerotsoa publish`)](./PUBLISH-SPEC.md) — local repo auto-discovery, CI-parity validation, GitHub OAuth Device Flow, and `dev`-targeted PRs
- [Static Registry API v1 & Schema v1.1](./REGISTRY-API-V1.md) — static JSON endpoints, signed checksums, additive `deploy` block, and cross-distro package mapping
- [Install-Step Standard](./INSTALL-STANDARD.md) — the 13 hard lint rules and 6 warnings shared by CI and `zerotsoa`

---

## 1. Design Principles & Pure-Rust Guarantees

1. **Zero Runtime Dependencies:** Ships as a single statically linked `musl` binary (`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`) with no Node.js, Python, glibc, OpenSSL, or `libgit2` requirement.
2. **Pure-Rust Stack:**
   - **TLS & HTTP:** `rustls` + `webpki-roots` via `ureq` (sync, minimal binary size ~4–7 MiB, fast compiles). Never links system OpenSSL (`native-tls`).
   - **Source Fetching:** Downloads pinned commit `.tar.gz` archives over HTTPS from GitHub, GitLab, and Codeberg (`flate2` + `tar`)—no `git` binary required to install dotfiles.
   - **Local Git Inspection (`publish`):** Pure-Rust `gix` (minimal crates) for reading `HEAD` SHA, remotes, tags, and tracked files.
   - **Validation & Integrity:** `jsonschema` (validating directly against `schema/config.schema.json`), `sha2` (script & manifest digests), `blake3` (local drift & CAS snapshots), `ed25519-dalek` / `minisign-verify` (registry manifest signatures).
   - **Diff & UX:** `clap` (derive + `clap_complete`), `similar` (unified colored diffs), `inquire`, `indicatif`, `owo-colors`.
3. **Zero Backend Preserved:** `zerotsoa` reads static JSON from `0xtsoa.dev` (or a configured tap) and writes directly to GitHub via the user's own OAuth/PAT credentials during `publish`. 0xTsoa remains 100% static and database-free.
4. **Full Backwards Compatibility:** All existing `configs/<author>/<slug>.json` entries, generated `install.sh` scripts, and XDG backup paths remain supported.

---

## 2. Monorepo Layout (`cli/`)

The Rust CLI lives in a dedicated Cargo workspace inside `0xTsoa` so schema definitions and lint/classifier test fixtures stay in lockstep with TypeScript CI:

```text
0xTsoa/
├── cli/
│   ├── Cargo.toml                  # Workspace root (resolver = "2")
│   ├── Cargo.lock
│   └── crates/
│       ├── zerotsoa-core/          # Pure library crate (no CLI/TTY coupling)
│       │   └── src/
│       │       ├── schema.rs       # Config structs, deploy block, jsonschema validator
│       │       ├── lint.rs         # 13 hard rules + 6 warnings (parity with src/lib/install-lint.ts)
│       │       ├── commands.rs     # Action AST classifier (parity with src/lib/commands.ts)
│       │       ├── registry.rs     # Static API v1 client, ETag cache, manifest signature check
│       │       ├── packages.rs     # Distro/PM detection + cross-distro package translation
│       │       ├── deploy/         # Path jail, CAS store, WAL, atomic rename, rollback, lockfile
│       │       ├── archive.rs      # Pinned GitHub/GitLab/Codeberg tarball fetcher + zip-slip guard
│       │       ├── publish/        # gix repo inspector, auto-discovery, GitHub Device Flow & PR API
│       │       └── admin/          # Registry/CI command implementations
│       └── zerotsoa-cli/           # Thin clap binary crate (bin name: "zerotsoa")
│           └── src/
│               ├── main.rs
│               ├── ui.rs           # Plan rendering, diffs, interactive prompts, JSON output
│               └── cmds/           # Subcommand dispatch
├── schema/config.schema.json       # Single source of truth consumed by TS and Rust
├── registry/packages.json          # Curated cross-distro package translation map
└── tests/fixtures/                 # Shared language-agnostic JSON fixtures (Vitest + cargo test)
    ├── install-lint-cases.json
    └── command-classify-cases.json
```

CI separation:
- `.github/workflows/validate.yml` runs Cargo checks/tests only when `cli/**`, `schema/**`, or `tests/fixtures/**` change (or on PRs into `dev`/`main`).
- Vercel builds ignore `cli/`-only commits so CLI work does not trigger unnecessary site rebuilds.
- Binary releases trigger on `cli-v*` tags via `.github/workflows/cli-release.yml` (`cargo-dist`).

---

## 3. Command Reference

### Global Flags

Available on every command:

| Flag | Description |
| :--- | :--- |
| `--json` | Emit machine-readable JSON on stdout (disables interactive prompts and color) |
| `-q`, `--quiet` | Suppress non-essential output |
| `-v`, `--verbose` | Increase diagnostic logging (`-vv` for HTTP/filesystem trace) |
| `--no-color` | Disable ANSI colors (also honors `NO_COLOR`) |
| `--registry <url>` | Override registry origin (default: `https://0xtsoa.dev` or `SITE_URL`) |
| `-h`, `--help` | Print command help |
| `-V`, `--version` | Print `zerotsoa` version and build target |

---

### 3.1 Top-Level End-User & Author Commands

| Command | Synopsis | Key Flags & Behavior |
| :--- | :--- | :--- |
| `zerotsoa search` | `zerotsoa search [query]` | `--wm <wm>`, `--distro <distro>`, `--style <style>`, `--category <cat>`, `--sort <votes\|stars\|updated>`, `--offline`. Searches cached `/api/v1/index.json` (refreshed via `ETag`). |
| `zerotsoa info` | `zerotsoa info <author>/<slug>` | `--readme` (display pinned README in pager), `--steps` (show classified install/deploy plan), `--json`. |
| `zerotsoa install` | `zerotsoa install <author>/<slug>` | `-n`/`--dry-run` (plan only, zero writes, no `sudo`), `--force` (replace conflicts after backup; proceed past unavailable packages), `-y`/`--yes` (non-interactive; conflicts kept unless `--force`), `--link` (symlink mode instead of default copy mode), `--skip-packages` (dotfiles only), `--ref <sha>` (override commit SHA with explicit warning), `--sandbox-preview` (optional `bwrap` dry-run for Tier-3 upstream installers). |
| `zerotsoa update` | `zerotsoa update [author/slug]` | `--all`, `--dry-run`, `--force`, `--yes`. Re-fetches latest pinned `source.ref` from registry and performs a 3-way diff/merge preserving local edits. |
| `zerotsoa remove` | `zerotsoa remove <author>/<slug>` | `--dry-run`, `--yes`. Restores pre-install snapshots for managed files (or removes newly created files into `undone/`), updates `lock.toml`, and prints the distro command to remove added packages. |
| `zerotsoa switch` | `zerotsoa switch <author>/<slug>` | `--dry-run`, `--yes`. Atomically swaps the active desktop setup for the same `wm`/`category` (fastest with `--link` / store-backed installs; backs up current edits first). |
| `zerotsoa status` | `zerotsoa status` | Lists installed entries from `lock.toml`, pinned SHAs, deployment tier, copy/link mode, and local drift counts (`clean`, `modified`, `missing`). |
| `zerotsoa diff` | `zerotsoa diff [author/slug]` | Shows colored unified diffs (`similar`) between currently deployed files in `$HOME` and the pinned package store. |
| `zerotsoa history` | `zerotsoa history [author/slug]` | Lists transaction log entries (`tx-id`, timestamp, entry, action, status, file count), including legacy `install.sh` `manifest.tsv` backups. |
| `zerotsoa rollback` | `zerotsoa rollback [tx-id]` | `--recover` (finish/undo an interrupted WAL transaction), `--dry-run`, `--yes`. Restores the specified (or latest) transaction and archives pre-rollback state into `undone/` so rollbacks are reversible. |
| `zerotsoa bundle` | `zerotsoa bundle export \| apply <file>` | `export` writes a reproducible `Zerotsoafile.toml` from `lock.toml`; `apply <file>` installs/syncs every pinned entry in order (`--dry-run`, `--yes`, `--link`). |
| `zerotsoa tap` | `zerotsoa tap add\|remove\|list [owner/repo]` | Registers additional 0xTsoa-compatible static/Git registries searched alongside the official registry. |
| `zerotsoa login` | `zerotsoa login` | `--with-token` (read PAT from stdin). Runs GitHub OAuth Device Flow (`public_repo` scope) and stores token in `0600` credentials file (or optional OS keyring). Also supports `zerotsoa logout` and `zerotsoa whoami`. |
| `zerotsoa publish` | `zerotsoa publish [path]` | `--repo <url>`, `--bump` (update `source.ref`/`version` from `.0xtsoa.json`), `--dry-run` (generate + validate locally without opening PR), `--via-issue` (submit via `new-config` issue bot without forking), `--yes`. See [PUBLISH-SPEC.md](./PUBLISH-SPEC.md). |
| `zerotsoa validate` | `zerotsoa validate [file...]` | Top-level author shortcut identical to `zerotsoa registry validate`. Flags: `--scripts`, `--network`, `--only <file...>`. Validates local `configs/<author>/<slug>.json` or `.0xtsoa.json` with 100% CI parity. |
| `zerotsoa completions` | `zerotsoa completions <bash\|zsh\|fish\|elvish>` | Outputs shell completion script to stdout. |

---

### 3.2 Maintainer & CI Commands (`zerotsoa registry <cmd>`)

All 11 existing scripts in `scripts/` map cleanly under `zerotsoa registry` (keeping top-level `zerotsoa --help` focused on desktop users and config authors, while `zerotsoa validate` is also available at the top level):

| Command | Replaces Script | Positional Args & Flags | Environment Variables |
| :--- | :--- | :--- | :--- |
| `zerotsoa registry validate` | `scripts/validate-configs.ts` | `--scripts`, `--network`, `--only <file...>` | `BASE_PATH`, `REPO_NAME`, `GITHUB_REPOSITORY` |
| `zerotsoa registry schema` | `scripts/generate-schema.ts` | `--check` *(fail if `schema/config.schema.json` is out of date)* | *(none)* |
| `zerotsoa registry issue-to-config` | `scripts/issue-to-config.ts` | `<issue-body-file> <github-author> [issue-number]` | `GITHUB_TOKEN` *(optional)* |
| `zerotsoa registry claim-entry` | `scripts/claim-entry.ts` | `<issue-body-file> <issue-opener> <issue-number>` | `GITHUB_TOKEN` *(optional)* |
| `zerotsoa registry entry-change` | `scripts/entry-change.ts` | `<issue-body-file> <issue-opener>` | `GITHUB_TOKEN` *(optional)* |
| `zerotsoa registry sync-upstream` | `scripts/sync-upstream.ts` | `--dry-run`, `--only <id...>` *(additive)* | `GITHUB_TOKEN` *(optional)* |
| `zerotsoa registry votes` | `scripts/fetch-votes.ts` | *(none)* | `GITHUB_TOKEN` *(optional)*, `REPO_OWNER`, `REPO_NAME`, `GITHUB_REPOSITORY` |
| `zerotsoa registry vote-issues` | `scripts/ensure-vote-issues.ts` | `--dry-run` *(additive)* | `GITHUB_TOKEN` *(required, `issues: write`)*, `REPO_OWNER`, `REPO_NAME`, `GITHUB_REPOSITORY`, `SITE_URL`, `BASE_PATH` |
| `zerotsoa registry check-live` | `scripts/check-live.ts` | *(none)* | `SITE_URL`, `REDIRECT_HOSTS` |
| `zerotsoa registry indexnow` | `scripts/indexnow.ts` | `--changed-since <sha>`, `--dry-run` | `INDEXNOW_KEY`, `SITE_URL`, `BASE_PATH` |
| `zerotsoa registry outreach` | `scripts/outreach.ts` | `--github`, `--sent <file>`, `--batch-size <n>` | `GITHUB_TOKEN`, `SITE_URL`, `BASE_PATH`, `REPO_OWNER`, `REPO_NAME`, `GITHUB_REPOSITORY` |

> **Migration Note:** Existing TypeScript scripts in `scripts/` remain operational during rollout so GitHub Actions workflows can migrate incrementally (starting with `validate` and `sync-upstream`) with full parity verification. The dangling `"ingest": "tsx scripts/ingest-configs.ts"` entry in `package.json` should be cleaned up during implementation.

---

## 4. XDG Paths & Environment Variables

`zerotsoa` preserves full path compatibility with `src/lib/installer-runtime.sh`:

| Purpose | Default Path | Override Env Var |
| :--- | :--- | :--- |
| Registry index cache & downloaded tarballs | `$HOME/.cache/0xtsoa` | `OXTSOA_DIR` (takes precedence) or `XDG_CACHE_HOME/0xtsoa` |
| Immutable unpacked package store | `$HOME/.local/share/0xtsoa/packages/<author>/<slug>/<sha>` | `XDG_DATA_HOME/0xtsoa` |
| Lockfile, WAL transactions, CAS backup store | `$HOME/.local/state/0xtsoa` | `XDG_STATE_HOME/0xtsoa` |
| Legacy `install.sh` backups (read-only/rollback compat) | `$HOME/.local/state/0xtsoa/backups/<slug>/<ts>/manifest.tsv` | `XDG_STATE_HOME/0xtsoa` |
| User config, taps, and `0600` credentials | `$HOME/.config/0xtsoa` | `XDG_CONFIG_HOME/0xtsoa` |

Additional recognized environment variables:
- `OXTSOA_YES=1` — Equivalent to `--yes` (mirrors `installer-runtime.sh`).
- `GITHUB_TOKEN` / `GH_TOKEN` — Reused automatically by `zerotsoa publish` and `zerotsoa registry` commands (precedence: `GITHUB_TOKEN` > `GH_TOKEN` > stored `zerotsoa login` token).
- `NO_COLOR` — Disables ANSI colors per [no-color.org](https://no-color.org/).
- `SITE_URL`, `BASE_PATH`, `REPO_OWNER`, `REPO_NAME`, `GITHUB_REPOSITORY`, `REDIRECT_HOSTS`, `INDEXNOW_KEY` — Preserved identically to `site.config.ts` and existing scripts.

---

## 5. Exit Codes

Stable exit codes for scripting and CI integration:

| Code | Meaning |
| ---: | :--- |
| `0` | Success (including `--dry-run` with clean plan) |
| `1` | General runtime, network, or validation error |
| `2` | Invalid CLI arguments or unknown flag |
| `3` | Plan blocked by file conflict or unavailable/unmapped package (rerun with `--force` or `--skip-packages`) |
| `4` | Authentication required, expired, or insufficient GitHub scope |
| `5` | Cryptographic integrity failure (manifest signature, tarball/script SHA-256, or backup BLAKE3 mismatch) |

---

## 6. Distribution Channels

1. **GitHub Releases (`cargo-dist`):** Prebuilt static `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` archives + `SHA256SUMS` + Sigstore build provenance attestation.
2. **AUR:** `zerotsoa-bin` (prebuilt musl binary) and `zerotsoa` (built from source).
3. **crates.io:** `cargo install zerotsoa --locked`.
4. **Nix Flake:** `nix run github:nyharena25/0xTsoa` / overlay package for NixOS users.
5. **Linux packages (Phase 2):** Homebrew/Linuxbrew tap, `.deb` (`cargo-deb`), and `.rpm` (`cargo-generate-rpm`).
