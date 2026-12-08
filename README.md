<div align="center">

  <a href="https://0xtsoa.dev">
    <img src=".github/assets/logo.png" alt="0xTsoa Linux Registry Logo" width="480" />
  </a>

  <h3>LINUX DESKTOP ARCHITECTURE MADE SIMPLE.</h3>

  <p>
    <a href="https://0xtsoa.dev">
      <img src="https://readme-typing-svg.demolab.com?font=JetBrains+Mono&weight=600&size=16&duration=2800&pause=1000&color=86DBCE&background=1E202B00&center=true&vCenter=true&width=520&lines=Zero+database+%C2%B7+Git-backed;Pure-Rust+zerotsoa+CLI+(Beta);Commit-pinned+%26+atomic+rollback;Wayland+and+X11+%C2%B7+Schema+validated" alt="Typing animation cycling: Zero database, Pure-Rust zerotsoa CLI (Beta), Commit-pinned and atomic rollback, Wayland and X11" />
    </a>
  </p>

  <p>
    0xTsoa (pronounced ZeroTsoa) is an open-source, Git-backed registry and pure-Rust CLI (Beta) for verifiable, reproducible Linux desktop configurations.
  </p>

  <p>
    <a href="https://0xtsoa.dev">
      <img src="https://img.shields.io/badge/LIVE_PLATFORM-0xtsoa.dev-86dbce?style=for-the-badge&logo=vercel&logoColor=D9E0EE&labelColor=1E202B" alt="Live Platform: 0xtsoa.dev" />
    </a>
    <a href="https://github.com/nyharena25/0xTsoa/releases/tag/cli-v0.1.0-beta.1">
      <img src="https://img.shields.io/badge/ZEROTSOA_CLI-BETA_v0.1.0--beta.1-f59e0b?style=for-the-badge&logo=rust&logoColor=1E202B&labelColor=1E202B" alt="ZeroTsoa CLI: Beta v0.1.0-beta.1" />
    </a>
    <a href="https://github.com/nyharena25/0xTsoa/actions/workflows/validate.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/nyharena25/0xTsoa/validate.yml?branch=main&style=for-the-badge&label=CI%20VALIDATION&color=8ad7eb&logo=githubactions&logoColor=D9E0EE&labelColor=1E202B" alt="CI Validation Status" />
    </a>
    <a href="https://github.com/nyharena25/0xTsoa/stargazers">
      <img src="https://img.shields.io/github/stars/nyharena25/0xTsoa?label=STARS&style=for-the-badge&logo=github&color=86dbd7&logoColor=D9E0EE&labelColor=1E202B" alt="GitHub Stars" />
    </a>
    <a href="https://0xtsoa.dev/index.json">
      <img src="https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2F0xtsoa.dev%2Findex.json&query=%24.length&label=CONFIGS%20INDEXED&style=for-the-badge&color=86dbce&logo=linux&logoColor=D9E0EE&labelColor=1E202B" alt="Configs Indexed" />
    </a>
    <a href="./LICENSE">
      <img src="https://img.shields.io/badge/LICENSE-MIT_%2F_CC_BY_4.0-8ad7eb?style=for-the-badge&logo=opensourceinitiative&logoColor=D9E0EE&labelColor=1E202B" alt="License: MIT and CC BY 4.0" />
    </a>
  </p>

  <p>
    <a href="https://0xtsoa.dev/"><b>Explore Platform</b></a> ·
    <a href="https://0xtsoa.dev/catalogue/"><b>Browse Catalogue</b></a> ·
    <a href="https://0xtsoa.dev/docs/zerotsoa-cli/"><b>CLI Guide (Beta)</b></a> ·
    <a href="https://github.com/nyharena25/0xTsoa/releases/tag/cli-v0.1.0-beta.1"><b>CLI Beta Release</b></a> ·
    <a href="https://0xtsoa.dev/docs/"><b>Docs</b></a> ·
    <a href="#what-is-0xtsoa"><b>What is 0xTsoa</b></a> ·
    <a href="#key-highlights"><b>Key Highlights</b></a> ·
    <a href="#visual-showcase"><b>Visual Showcase</b></a> ·
    <a href="#how-it-works"><b>How It Works</b></a> ·
    <a href="#tech-stack"><b>Tech Stack</b></a> ·
    <a href="#quick-start"><b>Quick Start</b></a> ·
    <a href="#submitting-a-setup"><b>Submit a Setup</b></a> ·
    <a href="#community"><b>Community</b></a>
  </p>

  <p>
    <img src=".github/assets/header-banner.svg" alt="0xTsoa animated architectural header banner" width="100%" />
  </p>

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="what-is-0xtsoa"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/info-dark.svg"><img src=".github/assets/icons/info.svg" width="20" height="20" align="top" alt="What is 0xTsoa icon"></picture> What is 0xTsoa

0xTsoa (pronounced ZeroTsoa) is an open-source, Git-backed registry and pure-Rust CLI (Beta) for Linux desktop configurations. It indexes complete dotfile setups alongside individual desktop components: window managers, compositors, status bars, widget engines, application launchers, notification daemons, docks, icon and cursor packs, GTK themes, color scheme generators, display managers, lock screens, boot themes, desktop extensions, ricing tools, and curated guides.

Every entry is a human-readable JSON file in `configs/<author>/<slug>.json`, validated against a strict Zod + JSON Schema v1.1 contract and referencing an upstream commit SHA or version tag. At build time, Astro compiles the registry into [0xtsoa.dev](https://0xtsoa.dev), curated `/docs/` guides, and Static Registry API v1 (`/api/v1/*`) — no database, no backend, just Git. Alongside the web registry, the pure-Rust `zerotsoa` CLI (Beta) brings guided TUI discovery, local OS compatibility checks, declarative deployment, BLAKE3 backups, and atomic WAL rollback directly to your Linux terminal.

Each configuration page and CLI entry brings together everything needed to audit and reproduce a desktop safely:

- **Overview & Assurance**: purpose, supported distributions, display server, window manager, key components, and assurance badges (**Schema validated**, **Source pinned**, **Script hash-checked**, **Install reviewed**, **Verified by author**).
- **Safe Installation & Rollback**: manual pinned steps checking out `{{ref}}`, a generated `--dry-run`/`--rollback` script, and instant `zerotsoa add <author>/<slug>` deployment (Beta) with BLAKE3 backups and crash-safe WAL recovery.
- **OS Compatibility Detection**: automated 6-distro compatibility scoring (`zerotsoa compat` locally and `compat-bot.yml` on configuration PRs).
- **Screenshots, Documentation & Upvotes**: fullscreen screenshot gallery, sanitized upstream README rendered at `source.ref`, keyboard shortcuts, and GitHub-backed community upvotes.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="key-highlights"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/sparkles-dark.svg"><img src=".github/assets/icons/sparkles.svg" width="20" height="20" align="top" alt="Key Highlights icon"></picture> Key Highlights

- <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/server-dark.svg"><img src=".github/assets/icons/server.svg" width="20" height="20" align="top" alt="Serverless icon"></picture> **100% Static and Zero-Database**: No database or backend session servers. Every desktop environment specification lives in an audit-ready, typed JSON file inside `configs/<author>/<slug>.json`.
- <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/shield-check-dark.svg"><img src=".github/assets/icons/shield-check.svg" width="20" height="20" align="top" alt="Security verification icon"></picture> **Three Separate Levels of Assurance**: Every entry is **Schema validated** (Zod schema, allowlisted screenshot hosts, and `{{ref}}` checkout in `git clone` steps). Entries using a 40-character commit SHA in `source.ref` are **Source pinned** (unlike Git tags, which can be moved upstream). Entries with an optional `install.script` are **Script hash-checked** (SHA-256 digest and 1 MiB limit checked in CI), and entries with `review.installReviewed` show who manually reviewed the install steps.
- <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/check-circle-dark.svg"><img src=".github/assets/icons/check-circle.svg" width="20" height="20" align="top" alt="Voting engine icon"></picture> **GitHub Issues Upvote Engine**: Each configuration has a dedicated GitHub issue labeled `vote` (`[0xTsoa] <author>/<slug>`). `+1` reactions (one per GitHub user) are tallied at build time into `src/generated/votes.json` and drive the Top 5 Spotlight.
- <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/refresh-cw-dark.svg"><img src=".github/assets/icons/refresh-cw.svg" width="20" height="20" align="top" alt="Synchronizer icon"></picture> **Sanitized README Snapshot & Nightly Upstream Sync**: Fetches and sanitizes upstream README files at `source.ref`, translates volatile `private-user-images.githubusercontent.com` links into permanent `github.com/user-attachments/assets/<uuid>` URLs, resolves relative paths, and opens a nightly pull request (`bot/upstream-sync`) when upstream refs advance while updating `src/generated/repo-stats.json`.
- <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/palette-dark.svg"><img src=".github/assets/icons/palette.svg" width="20" height="20" align="top" alt="Design system icon"></picture> **Neo-Brutalist Paper and Ink Design**: High-contrast, WCAG AAA accessible interface built with *Space Grotesk*, *Geist Variable*, *JetBrains Mono Variable*, and custom *BD Brick* typography.
- <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/search-dark.svg"><img src=".github/assets/icons/search.svg" width="20" height="20" align="top" alt="Search engine icon"></picture> **Instant Client Filtering and Offline Search**: Multi-facet filtering across 17 desktop categories, 21 window managers, 14 aesthetic styles, and 13 distributions, paired with Pagefind static full-text search, curated `/docs/` guides (including [`/docs/zerotsoa-cli/`](https://0xtsoa.dev/docs/zerotsoa-cli/)), and Static Registry API v1 (`/api/v1/index.json`, `/api/v1/packages.json`, `/api/v1/manifest.sha256`).
- <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/terminal-dark.svg"><img src=".github/assets/icons/terminal.svg" width="20" height="20" align="top" alt="ZeroTsoa CLI icon"></picture> **Pure-Rust `zerotsoa` CLI, Guided TUI & Compatibility Bot**: Single static Linux binary (`x86_64` and `aarch64`, zero C/OpenSSL dependencies) with a 3-step beginner TUI (`zerotsoa`), compact inline search (`zerotsoa search`), instant safe installs (`zerotsoa add`), BLAKE3 backups + WAL rollback (`zerotsoa rollback`), offline resilience, custom registry taps, creator auto-PR publishing (`zerotsoa publish`), and a 6-distro PR Compatibility Bot (`zerotsoa registry compat-bot`).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="visual-showcase"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/image-dark.svg"><img src=".github/assets/icons/image.svg" width="20" height="20" align="top" alt="Visual Showcase icon"></picture> Visual Showcase

<div align="center">

### 01. Home
<p>Registry landing page featuring the one-line <code>zerotsoa</code> CLI (Beta) install bar, How 0xTsoa Works cards, a Top 5 Spotlight, and curated topic guides.</p>
<img src=".github/assets/screenshots/01-home.png" alt="0xTsoa home page" width="100%" />

<br/><br/>

### 02. Catalogue and Filters
<p>Every entry in one list, filterable by desktop part, window manager, theme style and distribution, and sortable by upvotes, date or upstream stars.</p>
<img src=".github/assets/screenshots/02-catalogue.png" alt="0xTsoa catalogue with desktop-part, window manager, style and distribution filters" width="100%" />

<br/><br/>

### 03. Configuration Overview
<p>Difficulty, what an install changes, how to undo it, maintenance status and pinned version at a glance, with a community upvote counter.</p>
<img src=".github/assets/screenshots/03-overview.png" alt="0xTsoa configuration page with its At a glance summary" width="100%" />

<br/><br/>

### 04. Installation and Deployment
<p>What the install changes and how to recover, manual steps pinned to the reviewed commit, a guided <code>--dry-run</code>/<code>--rollback</code> script, and instant <code>zerotsoa</code> CLI (Beta) deployment.</p>
<img src=".github/assets/screenshots/04-install.png" alt="0xTsoa installation steps and script download" width="100%" />

<br/><br/>

### 05. Screenshot Gallery and Upstream README
<p>Fullscreen screenshot gallery and an excerpt of the project's README, rendered and sanitized at the pinned commit.</p>
<img src=".github/assets/screenshots/05-gallery-readme.png" alt="0xTsoa screenshot gallery and upstream README excerpt" width="100%" />

<br/><br/>

### 06. Keyboard Shortcuts
<p>The setup's key bindings at a glance: keys, action and effect.</p>
<img src=".github/assets/screenshots/06-keybindings.png" alt="0xTsoa keyboard shortcuts table" width="100%" />

<br/><br/>

### 07. Contribute
<p>Three ways to submit a setup: instant CLI publishing (<code>zerotsoa publish</code>), a GitHub issue form that opens a pull request automatically, or a direct pull request against <code>dev</code>.</p>
<img src=".github/assets/screenshots/07-contribute.png" alt="0xTsoa contribution page" width="100%" />

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="how-it-works"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/cpu-dark.svg"><img src=".github/assets/icons/cpu.svg" width="20" height="20" align="top" alt="How It Works icon"></picture> How It Works

0xTsoa operates entirely through Git and GitHub Actions without any external database:

1. **Submission**: A contributor publishes directly from a dotfiles repo via `zerotsoa publish`, submits the **Submit a Linux Desktop Project** issue form (`new-config.yml`), or opens a direct pull request adding `configs/<author>/<slug>.json` against `dev`.
2. **Automated PR Generation (`issue-to-pr.yml`)**: When an issue labeled `new-config` is opened (or relabeled `regenerate` by a maintainer after edits), `scripts/issue-to-config.ts` parses the markdown fields, verifies GitHub repo ownership (`scripts/ownership.ts`), computes the SHA-256 hash of any external `.sh` installer if omitted, validates the resulting JSON against `src/lib/schema.ts`, and opens a pull request targeting `dev` on branch `config/issue-<number>` (or comments validation errors back onto the issue).
3. **Validation, Ownership & Compatibility CI (`validate.yml`, `pr-ownership-check.yml`, `compat-bot.yml`)**: On every pull request and push, `scripts/validate-configs.ts --scripts` verifies directory/slug format, duplicate/case-colliding IDs, `author.github` match, the Zod + Schema v1.1 contract (including `{{ref}}` checkout and install-lint rules), allowed screenshot domains, and `install.script` SHA-256 hashes. Config PRs also run `--network --only` on changed entries, verify author ownership (`pr-ownership-check.yml`), receive an automated 6-distro OS Compatibility Report (`compat-bot.yml` via `zerotsoa registry compat-bot`), run the full Vitest suite (26+ test files) + Astro build, and run `cargo test` + `cargo clippy --all-targets -- -D warnings` (`validate-cli`) whenever `cli/**` changes.
4. **Nightly Upstream Sync (`sync-upstream.yml`)**: Every night at `02:23 UTC`, `scripts/sync-upstream.ts` queries `git ls-remote` across all indexed repositories, updates `source.ref` to the latest default-branch commit SHA (leaving `updatedAt` untouched), sets `version` only when a version-like tag's peeled commit matches the new ref, updates star counts in `src/generated/repo-stats.json`, and opens a pull request targeting `dev` on branch `bot/upstream-sync` with a compare-link summary.
5. **Promotion, Releases & Static Build (`dev` → `main` → `production`)**: Verified changes on `dev` are promoted to `main` (enforced by `main-gate.yml`), then fast-forwarded to `production` for live deployment at `https://0xtsoa.dev`. On `main` and nightly at `03:17 UTC`, `deploy.yml` ensures every config has a closed `vote` issue (`scripts/ensure-vote-issues.ts`) and triggers the Vercel deploy hook (`prebuild` fetches votes, `astro build` emits static pages, `/index.json`, and Static Registry API v1 `/api/v1/*`, and `pagefind` builds the offline search index). `attest-installers.yml` signs generated installers with GitHub build provenance, and `cli-v*` tags trigger `cli-release.yml` to publish static musl `zerotsoa` binaries (`x86_64` & `aarch64`) with `SHA256SUMS`.

<p align="center">
  <img src=".github/assets/architecture-flow.svg" alt="0xTsoa architecture and CI/CD data flow diagram" width="100%" />
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="tech-stack"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/layers-dark.svg"><img src=".github/assets/icons/layers.svg" width="20" height="20" align="top" alt="Tech Stack icon"></picture> Tech Stack

<p align="center">
  <a href="https://astro.build/">
    <img src="https://img.shields.io/badge/ASTRO-7.x-86dbce?style=for-the-badge&logo=astro&logoColor=D9E0EE&labelColor=1E202B" alt="Astro 7.x" />
  </a>
  <a href="https://www.rust-lang.org/">
    <img src="https://img.shields.io/badge/RUST-ZEROTSOA_CLI-8ad7eb?style=for-the-badge&logo=rust&logoColor=D9E0EE&labelColor=1E202B" alt="Rust: zerotsoa CLI" />
  </a>
  <a href="https://www.typescriptlang.org/">
    <img src="https://img.shields.io/badge/TYPESCRIPT-6.x-86dbd7?style=for-the-badge&logo=typescript&logoColor=D9E0EE&labelColor=1E202B" alt="TypeScript 6.x" />
  </a>
  <a href="https://nodejs.org/">
    <img src="https://img.shields.io/badge/NODE.JS-%3E%3D20-86dbce?style=for-the-badge&logo=nodedotjs&logoColor=D9E0EE&labelColor=1E202B" alt="Node.js 20 or higher" />
  </a>
  <a href="https://pagefind.app/">
    <img src="https://img.shields.io/badge/PAGEFIND-1.5-8ad7eb?style=for-the-badge&logo=rust&logoColor=D9E0EE&labelColor=1E202B" alt="Pagefind 1.5" />
  </a>
  <a href="https://github.com/features/actions">
    <img src="https://img.shields.io/badge/GITHUB_ACTIONS-CI%2FCD-86dbd7?style=for-the-badge&logo=githubactions&logoColor=D9E0EE&labelColor=1E202B" alt="GitHub Actions CI/CD" />
  </a>
  <a href="https://vitest.dev/">
    <img src="https://img.shields.io/badge/VITEST-5.x-86dbce?style=for-the-badge&logo=vitest&logoColor=D9E0EE&labelColor=1E202B" alt="Vitest 5.x" />
  </a>
</p>

| Layer | Technology | Purpose |
| :--- | :--- | :--- |
| **Static Site Engine** | [Astro 7](https://astro.build/) & MDX | Content-driven static site generation, curated `/docs/` guides, and Static Registry API v1 |
| **CLI & Guided TUI (`cli/`)** | [Rust](https://www.rust-lang.org/) (`zerotsoa-core`, `zerotsoa-cli`) | Zero-dependency static Linux musl binary (`clap`, `ratatui`, `rustls`, `blake3`), OS compat detector, transactional deploy & WAL rollback |
| **Web Runtime & Scripts** | [TypeScript 6](https://www.typescriptlang.org/) and [Node.js >= 20](https://nodejs.org/) | Strictly typed build scripts (`tsx`), schema definitions, and route handlers |
| **Styling and Design** | [Tailwind CSS v4](https://tailwindcss.com/) | Paper and Ink design tokens, WCAG AAA contrast ratios, and responsive layouts |
| **Schema and Validation** | [Zod 4](https://zod.dev/) and [JSON Schema v1.1](https://json-schema.org/) | Single-source schema validation (`src/lib/schema.ts`, `schema/config.schema.json`, and Rust parity tests) |
| **Offline Search** | [Pagefind 1.5](https://pagefind.app/) | Static full-text search index generated post-build inside `dist/` |
| **Markdown Pipeline** | [Marked 18](https://marked.js.org/) and [sanitize-html](https://github.com/apostrophecms/sanitize-html) | Safe GitHub Flavored Markdown rendering, alert callouts, and relative URL rewriting |
| **Testing and CI/CD** | [Vitest 5](https://vitest.dev/), `cargo test` / `clippy`, ShellCheck, and [GitHub Actions](https://github.com/features/actions) | 26+ Vitest suites, Cargo tests, automated issue-to-PR bot, 6-distro Compatibility Bot, build attestations, and nightly sync |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="quick-start"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/terminal-dark.svg"><img src=".github/assets/icons/terminal.svg" width="20" height="20" align="top" alt="Quick Start icon"></picture> Quick Start

<p align="center">
  <img src=".github/assets/quickstart-terminal.svg" alt="Animated terminal demonstrating zerotsoa CLI install, OS compatibility check, dry-run preview, and Guided TUI" width="100%" />
</p>

### Install & Use `zerotsoa` CLI (Beta)

Install the pure-Rust `zerotsoa` binary (static Linux musl for `x86_64` & `aarch64`, SHA-256 verified against `SHA256SUMS`, no `sudo` required):

```bash
# Install zerotsoa to ~/.local/bin
curl -fsSL https://0xtsoa.dev/install.sh | sh

# Launch the beginner-friendly guided terminal interface (auto-detects your OS)
zerotsoa

# Compact inline search without opening the full interface
zerotsoa search hypr waybar

# Instant install directly with preview and automatic backups
zerotsoa add alexays/waybar --dry-run
zerotsoa add alexays/waybar -y

# Check OS compatibility, inspect installed setups, or undo cleanly
zerotsoa compat
zerotsoa installed
zerotsoa uninstall        # interactive one-by-one (or --all)
zerotsoa rollback
zerotsoa --help
```

> **Beta note:** You can also build `zerotsoa` directly from source (`cargo build --manifest-path cli/Cargo.toml --release`). See the [ZeroTsoa CLI Guide](https://0xtsoa.dev/docs/zerotsoa-cli/) and [CLI Wiki Reference](https://github.com/nyharena25/0xTsoa/wiki/ZeroTsoa-CLI-and-TUI).

### Prerequisites (Local Development)
- Node.js `>= 20` & `npm`
- Rust (`cargo`, `rustc`, `clippy`) *(optional — required when developing `cli/`)*

### Local Development

```bash
# 1. Clone the repository
git clone https://github.com/nyharena25/0xTsoa.git
cd 0xTsoa

# 2. Install dependencies
npm install

# 3. Start the local Astro development server (http://localhost:4321/)
npm run dev

# 4. Validate all configs/<author>/<slug>.json files against the schema
npm run validate

# 5. Run Astro type checking and the Vitest unit test suite
npm run check

# 6. Build the production static site and Pagefind index (runs prebuild vote fetch first)
npm run build

# 7. Preview the production build locally
npm run preview

# 8. (Optional) Test, lint, and build the pure-Rust zerotsoa CLI workspace
cargo test --manifest-path cli/Cargo.toml
cargo clippy --manifest-path cli/Cargo.toml --all-targets -- -D warnings
cargo build --manifest-path cli/Cargo.toml --release
```

### All Available `npm` Scripts (`package.json`)

| Script | Command | Description |
| :--- | :--- | :--- |
| `npm run dev` | `astro dev` | Starts the local development server on `http://localhost:4321/` |
| `npm run prebuild` | `tsx scripts/fetch-votes.ts` | Runs automatically before `npm run build` to fetch `+1` vote counts into `src/generated/votes.json` |
| `npm run build` | `astro build && pagefind --site dist` | Builds the static site to `dist/` and generates the Pagefind search index |
| `npm run build:site` | `astro build` | Builds the static Astro site to `dist/` without regenerating Pagefind |
| `npm run preview` | `astro preview` | Serves the built `dist/` folder locally |
| `npm run check` | `astro check && vitest run` | Runs Astro diagnostics and the full Vitest test suite |
| `npm run typecheck` | `astro check` | Runs Astro and TypeScript diagnostics only |
| `npm test` | `vitest run` | Executes the Vitest unit test suite in `tests/` |
| `npm run validate` | `tsx scripts/validate-configs.ts` | Validates `configs/<author>/<slug>.json` files (`--scripts` checks script SHA-256 hashes; `--network` checks remote URLs and hashes; `--only <file...>` restricts to given files) |
| `npm run schema` | `tsx scripts/generate-schema.ts` | Regenerates `schema/config.schema.json` from `src/lib/schema.ts` |
| `npm run votes` | `tsx scripts/fetch-votes.ts` | Fetches `+1` reactions on `vote` issues into `src/generated/votes.json` |
| `npm run sync-upstream` | `tsx scripts/sync-upstream.ts` | Updates `source.ref`, matching `version` tags, `src/generated/repo-stats.json`, and writes `sync-summary.md` |
| `npm run vote-issues` | `tsx scripts/ensure-vote-issues.ts` | Creates missing `[0xTsoa] <author>/<slug>` vote issues (requires `GITHUB_TOKEN`) |
| `npm run issue-to-config` | `tsx scripts/issue-to-config.ts` | Converts a `new-config.yml` issue markdown file into `configs/<author>/<slug>.json` |
| `npm run claim-entry` | `tsx scripts/claim-entry.ts` | Processes author ownership claim issues (`claim-entry.yml`) |
| `npm run entry-change` | `tsx scripts/entry-change.ts` | Verifies owner/reporter status on entry update or removal requests (`entry-change.yml`) |
| `npm run check-live` | `tsx scripts/check-live.ts` | Verifies live production endpoints, security headers, and metadata on `https://0xtsoa.dev` |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="submitting-a-setup"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/git-pull-request-dark.svg"><img src=".github/assets/icons/git-pull-request.svg" width="20" height="20" align="top" alt="Submitting a Setup icon"></picture> Submitting a Setup

You can add your Linux desktop setup, theme, bar, launcher, or tool in three ways:

1. **Instant CLI Publishing (`zerotsoa publish`)**: Authenticate once (`zerotsoa login`), run `zerotsoa publish --dry-run` inside your dotfiles repository to auto-discover and validate a Schema v1.1 manifest locally, then run `zerotsoa publish` to open a pull request directly against `dev`.
2. **No-Code Issue Form**: Open the [Submit a Linux Desktop Project](https://github.com/nyharena25/0xTsoa/issues/new?template=new-config.yml) issue template. Fill in your repository URL, commit SHA or version tag, screenshot URLs, and installation commands. Our `issue-to-pr.yml` workflow generates `configs/<your-username>/<slug>.json`, computes any missing script SHA-256 checksum, validates the file, and opens a pull request against `dev`.
3. **Direct Pull Request**: Fork the repository, create `configs/<your-github-username>/<slug>.json` conforming to [`schema/config.schema.json`](./schema/config.schema.json), run `npm run validate` (or `zerotsoa validate`), and open a pull request targeting **`dev`**.

Read the complete [Contribution Guide](./CONTRIBUTING.md) for the full JSON schema table, screenshot host rules, and review workflow.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="community"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/users-dark.svg"><img src=".github/assets/icons/users.svg" width="20" height="20" align="top" alt="Community icon"></picture> Community

Join the 0xTsoa community to share rices, request configurations, ask troubleshooting questions, and vote on setups:

- **Documentation Wiki**: [github.com/nyharena25/0xTsoa/wiki](https://github.com/nyharena25/0xTsoa/wiki) (including [ZeroTsoa CLI & TUI Reference](https://github.com/nyharena25/0xTsoa/wiki/ZeroTsoa-CLI-and-TUI))
- **GitHub Discussions**: [github.com/nyharena25/0xTsoa/discussions](https://github.com/nyharena25/0xTsoa/discussions)
- **Community Upvote Issues**: [Vote Issues (`label:vote`)](https://github.com/nyharena25/0xTsoa/issues?q=is%3Aissue+label%3Avote)


<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="security"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/shield-check-dark.svg"><img src=".github/assets/icons/shield-check.svg" width="20" height="20" align="top" alt="Security icon"></picture> Security

0xTsoa enforces multiple layers of security and reproducibility checks across CI and build pipelines:

- **Pinned Upstream References**: `source.ref` must be a full 40-character hexadecimal Git commit SHA or a version tag (`v1.2.0`, `release-1`). Moving branch names (`main`, `master`, `dev`, `develop`, `HEAD`, `latest`, `trunk`) are rejected by `isPinnedRef()` in `src/lib/schema.ts`, and every `git clone` step must check out `{{ref}}`. Because Git tags can be moved by upstream authors, only 40-character commit SHAs are immutable and receive the **Source pinned** assurance badge.
- **Hash-Checked Installation Scripts**: When an optional `install.script.url` is provided, it must point to a raw file URL at a commit SHA or version tag on `github.com`, `raw.githubusercontent.com`, `gitlab.com`, or `codeberg.org`, paired with a 64-character lowercase hex `sha256` digest. CI (`validate-configs.ts --scripts` and `--network`) downloads up to 1 MiB and checks that the SHA-256 digest matches.
- **Screenshot Host Allowlist**: External screenshots are restricted to `ALLOWED_IMAGE_HOSTS` defined in `site.config.ts`: `raw.githubusercontent.com`, `user-images.githubusercontent.com`, `private-user-images.githubusercontent.com`, `github.com`, `i.imgur.com`, `i.redd.it`, `codeberg.org`, and `gitlab.com`.
- **Sanitized Markdown Rendering**: All upstream README files are sanitized through `sanitize-html` in `src/lib/readme.ts` with an explicit tag and attribute allowlist before static HTML output.
- **Hardened HTTP Headers**: Production deployments on Vercel (`vercel.json`) and Astro's CSP configuration serve `Content-Security-Policy`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: strict-origin-when-cross-origin`, `Permissions-Policy: camera=(), microphone=(), geolocation=()`, and `Strict-Transport-Security`.
- **`zerotsoa` CLI Supply-Chain & Local Safety**: The official installer (`https://0xtsoa.dev/install.sh`) verifies binary downloads against `SHA256SUMS` before extracting into `~/.local/bin` (no `sudo` required). At runtime, `zerotsoa` enforces `$HOME` path jailing, pre-flight `--dry-run` plans, BLAKE3 content-addressed backups, crash-safe write-ahead log (WAL) rollback (`zerotsoa rollback --recover`), and GitHub Actions build provenance attestations (`attest-installers.yml` and `cli-release.yml`).

Always inspect any shell command or upstream script before running it on your machine. Every detail page with an external install script includes a direct **View source** link to the human-readable blob URL and a one-click SHA-256 checksum copy button.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="license-and-attribution"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/scale-dark.svg"><img src=".github/assets/icons/scale.svg" width="20" height="20" align="top" alt="License and Attribution icon"></picture> License and Attribution

0xTsoa separates platform code licensing from registry data and upstream author assets:

1. **Platform & CLI Source Code (`src/`, `cli/`, `scripts/`, `schema/`, `tests/`)**: Licensed under the [MIT License](./LICENSE), Copyright (c) 2026 0xTsoa Contributors.
2. **Configuration Registry Metadata (`configs/*/*.json`)**: All structured JSON metadata records under `configs/` are licensed under the [Creative Commons Attribution 4.0 International License (CC BY 4.0)](./configs/LICENSE). You are free to share and adapt the registry metadata for any purpose, provided you give appropriate credit.
3. **Third-Party Dotfiles, Wallpapers, and Screenshots**: 0xTsoa does not claim ownership over the external repositories, dotfiles, themes, wallpapers, or screenshots indexed in the registry. Each upstream project remains under its author's own license (as recorded in the entry's SPDX `license` field), and all screenshots and wallpapers remain the property of their respective creators.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="star-history"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/trending-up-dark.svg"><img src=".github/assets/icons/trending-up.svg" width="20" height="20" align="top" alt="Star History icon"></picture> Star History

<div align="center">
  <a href="https://star-history.com/#nyharena25/0xTsoa&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=nyharena25/0xTsoa&type=Date&theme=dark" />
      <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=nyharena25/0xTsoa&type=Date" />
      <img alt="Star History Chart for nyharena25/0xTsoa" src="https://api.star-history.com/svg?repos=nyharena25/0xTsoa&type=Date" width="100%" />
    </picture>
  </a>
</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/section-divider-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/section-divider.svg">
  <img src=".github/assets/section-divider.svg" alt="Animated section divider" width="100%" height="12" />
</picture>

<a id="contributors"></a>
## <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/icons/users-dark.svg"><img src=".github/assets/icons/users.svg" width="20" height="20" align="top" alt="Contributors icon"></picture> Contributors

<div align="center">
  <a href="https://github.com/nyharena25/0xTsoa/graphs/contributors">
    <img src="https://contrib.rocks/image?repo=nyharena25/0xTsoa" alt="0xTsoa repository contributors generated by contrib.rocks" />
  </a>
</div>
