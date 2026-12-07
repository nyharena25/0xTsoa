# Auto-PR Generator (`zerotsoa publish`) Specification

`zerotsoa publish` automates creating or updating a 0xTsoa registry entry directly from an author's local dotfiles repository—handling metadata discovery, commit SHA pinning, CI-parity validation, forking, committing, and opening a Pull Request against `nyharena25/0xTsoa:dev` in under a minute without a backend server or external CLI dependencies.

---

## 1. User Workflows

| Command | Use Case |
| :--- | :--- |
| `zerotsoa publish [path]` | Interactive publish from a local Git repository (default `.`). Auto-discovers metadata, validates locally, and opens a PR against `dev`. |
| `zerotsoa publish --repo <url>` | Publish a remote GitHub/GitLab/Codeberg repository without a local checkout. |
| `zerotsoa publish --bump` | Non-interactive update using a saved `.0xtsoa.json` manifest: bumps `source.ref` to current pushed `HEAD` (and `version` if tagged), validates, and opens an update PR. |
| `zerotsoa publish --dry-run` | Runs auto-discovery, generates the JSON entry, and runs full local + network validation without touching GitHub. |
| `zerotsoa publish --via-issue` | Submits a structured `new-config` GitHub issue instead of forking, delegating PR creation to `.github/workflows/issue-to-pr.yml`. |

---

## 2. Local Repository Auto-Discovery

Using pure-Rust `gix` (no `libgit2`, no shell `git`), `zerotsoa publish` inspects the repository and pre-fills ~75% of the schema:

### 2.1 Source & Pinning
- **Remote URL:** Reads `origin` URL and normalizes SSH forms (`git@github.com:owner/repo.git` → `https://github.com/owner/repo`). Verifies host is in `SOURCE_HOSTS` (`github.com`, `gitlab.com`, `codeberg.org`).
- **Commit SHA (`source.ref`):** Reads full 40-char `HEAD` commit SHA. Warns if working tree has uncommitted changes, and **verifies `HEAD` exists on the remote** before proceeding (prevents publishing unpushed local commits).
- **Version (`version`):** Checks whether a semver-like tag (`v1.2.0`, `2026.10.01`, etc.) peels to `HEAD`; sets `version` only when it matches `source.ref` (matching [scripts/sync-upstream.ts](../scripts/sync-upstream.ts)).

### 2.2 License, Desktop Stack & Mapping Fingerprinting
- **SPDX License (`license`):** Inspects `LICENSE`, `LICENSE.md`, `COPYING` to suggest the matching SPDX identifier (`MIT`, `GPL-3.0-only`, `Apache-2.0`, `BSD-3-Clause`, `MPL-2.0`, `CC0-1.0`).
- **Component Detection (`wm`, `displayServer`, `category`, `specs`, `tags`, `deploy.mappings`):** Scans top-level and `.config/` directory trees:
  - Compositors / WMs: `hypr/` (`hyprland`, `wayland`), `sway/` (`sway`, `wayland`), `niri/` (`niri`, `wayland`), `river/` (`river`, `wayland`), `i3/` (`i3`, `x11`), `bspwm/` (`bspwm`, `x11`), `awesome/` (`awesome`, `x11`), `qtile/` (`qtile`, `both`).
  - Bars & Widgets: `waybar/` → `specs.bar`, `polybar/` → `specs.bar`, `eww/` / `quickshell/` / `ags/` → `specs.bar` / `widgets`.
  - Terminals & Launchers: `kitty/`, `alacritty/`, `foot/`, `wezterm/`, `ghostty/` → `specs.terminal`; `rofi/`, `fuzzel/`, `wofi/`, `walker/`, `anyrun/` → `specs.launcher`.
  - Notifications, Shell, Editor: `dunst/`, `mako/`, `swaync/` → `specs.notifications`; `fish/`, `.zshrc`, `.bashrc` → `specs.shell`; `nvim/` → `specs.editor`.
  - Automatically proposes declarative `deploy.mappings` (e.g., `{ "from": ".config/hypr", "to": "~/.config/hypr" }`) **plus** standard `install.steps` using `{{ref}}` for backwards compatibility with the web installer.

### 2.3 Screenshot Auto-Discovery
- Parses `README.md` for Markdown/HTML image URLs.
- Keeps URLs whose host is in `ALLOWED_IMAGE_HOSTS` (`raw.githubusercontent.com`, `user-images.githubusercontent.com`, `private-user-images.githubusercontent.com`, `github.com`, `i.imgur.com`, `i.redd.it`, `codeberg.org`, `gitlab.com`).
- Automatically converts **committed repo-relative images** (e.g., `./assets/desktop.png`) into pinned raw URLs:
  - GitHub: `https://raw.githubusercontent.com/<owner>/<repo>/<sha>/<path>`
  - GitLab: `https://gitlab.com/<owner>/<repo>/-/raw/<sha>/<path>`
  - Codeberg: `https://codeberg.org/<owner>/<repo>/raw/commit/<sha>/<path>`

### 2.4 Repeatable Local Manifest (`.0xtsoa.json`)
After confirmation, `zerotsoa publish` optionally saves a `.0xtsoa.json` file in the author's repository (excluding transient fields) so future releases only require `zerotsoa publish --bump`.

---

## 3. Local Pre-Flight Validation (100% CI Parity)

Before authenticating or calling the GitHub PR API, `zerotsoa publish` runs the exact validation suite enforced by [scripts/validate-configs.ts](../scripts/validate-configs.ts) and [src/lib/install-lint.ts](../src/lib/install-lint.ts):

1. **JSON Schema:** Validates generated entry against `schema/config.schema.json` using `jsonschema`.
2. **Path & Slug Rules:** Enforces `^[a-z0-9][a-z0-9-]{2,47}$` slug, `configs/<author.github>/<slug>.json` folder match, and checks `/api/v1/index.json` for case-insensitive ID collisions (distinguishing clean `create` vs `update`).
3. **Install-Step Standard:** Evaluates all 13 hard lint rules (`remote-exec`, `unpinned-download`, `unpinned-clone`, `destructive`, `overwrite-redirect`, `root-shell`, `sudo-home`, `hardcoded-home`, `interactive`, `boot-config`, `system-upgrade`, `security-off`, `system-pip-npm`, `display-manager`) and surfaces all 6 warnings (`aur-other-distros`, `aur-git`, `system-change`, `upstream-installer`, `services`, `cargo-go-unpinned`).
4. **Network & Tree Checks:**
   - Verifies `source.ref` exists on the upstream forge.
   - Verifies every path in `repoPathsInSteps` and `deploy.mappings[].from` exists in the commit tree at `source.ref`.
   - Verifies every screenshot URL returns HTTP 2xx on an allowlisted host.
   - If `install.script` is provided, downloads up to 1 MiB and verifies (or auto-computes) its 64-char SHA-256 digest.

Any hard error aborts locally with exact field/rule diagnostics (exit code `1`).

---

## 4. Authentication & GitHub REST PR Pipeline

### 4.1 Token Resolution & OAuth Device Flow
`zerotsoa` resolves GitHub credentials in this order:
1. `GITHUB_TOKEN` environment variable
2. `GH_TOKEN` environment variable
3. Stored token from `zerotsoa login` (`$XDG_CONFIG_HOME/0xtsoa/credentials.toml`, mode `0600`; optional OS keyring when D-Bus Secret Service is active)
4. Interactive **GitHub OAuth Device Flow** (triggered automatically if unauthenticated):
   - Uses a registered public GitHub OAuth App / GitHub App `client_id` embedded in the binary (Device Flow requires **no client secret** and **no backend server**).
   - Requests `public_repo` scope via `POST https://github.com/login/device/code`.
   - Prints verification URL + one-time user code, polls `POST https://github.com/login/oauth/access_token`, and persists the token with `0600` permissions.

### 4.2 Pure-Rust REST API PR Submission (Zero Local Clone of `0xTsoa`)

All GitHub operations run over `ureq` + `rustls`:

1. **Identity & Ownership Check:** `GET /user` → gets authenticated `login`. Checks ownership against `source.repo` using the exact logic of [scripts/ownership.ts](../scripts/ownership.ts) (owner match or `GET /orgs/{org}/public_members/{user}` returning `204`).
2. **Fork (Idempotent):** `POST /repos/nyharena25/0xTsoa/forks` → creates or returns existing `<login>/0xTsoa` fork. Polls `GET /repos/<login>/0xTsoa` with exponential backoff (up to 30s) until ready.
3. **Sync Upstream `dev`:**
   - `GET /repos/nyharena25/0xTsoa/git/ref/heads/dev` → reads authoritative upstream `dev` SHA (`base_sha`).
   - `POST /repos/<login>/0xTsoa/merge-upstream` (`{ "branch": "dev" }`) to keep fork's `dev` current.
4. **Create Feature Branch on Fork:**
   - Branch name: `publish/<author>-<slug>` (or `publish/<author>-<slug>-<short-sha>` if updating an existing branch).
   - `POST /repos/<login>/0xTsoa/git/refs` pointing at `base_sha`.
5. **Commit Config JSON via Contents API:**
   - Checks `GET /repos/<login>/0xTsoa/contents/configs/<author>/<slug>.json?ref=publish/...` for existing file `sha` (required for updates).
   - `PUT /repos/<login>/0xTsoa/contents/configs/<author>/<slug>.json` with Base64-encoded 2-space pretty JSON + trailing newline and Conventional Commit message:
     - New entry: `feat(config): add <author>/<slug> configuration`
     - Update: `fix(config): update <author>/<slug> to <short-sha>`
6. **Open Pull Request Targeting `dev`:**
   - `POST /repos/nyharena25/0xTsoa/pulls` with:
     - `head`: `<login>:publish/<author>-<slug>`
     - `base`: **`"dev"`** *(mandatory!)*
     - `title`: `[Config] add: <Name> (<author>/<slug>)` (or `update:`)
     - `body`: Structured summary including repo URL, pinned SHA, ownership check status, deployment tier, local lint summary, and `Published via zerotsoa CLI vX.Y.Z`.
7. Prints the live PR URL on stdout (or structured JSON when `--json` is passed).

---

## 5. Repository Governance & Compatibility Rules

`zerotsoa publish` strictly enforces 0xTsoa's existing repository gates:

1. **Base Branch Is Always `dev`:** [.github/workflows/main-gate.yml](../.github/workflows/main-gate.yml) rejects any PR targeting `main` that does not come from `nyharena25/0xTsoa:dev`. `zerotsoa publish` hardcodes `base: "dev"` by default.
2. **Author Credit Matches Upstream Owner:** When `source.repo` is on GitHub, `configs/<author>/<slug>.json` credits the GitHub repository owner (`author.github`), matching [scripts/issue-to-config.ts](../scripts/issue-to-config.ts). Non-owners can still submit entries (unverified), while updates to an already-listed entry require ownership or maintainer review.
3. **Protected Fields Are Never Forged:**
   - New entries **never** include `author.verified` or `review`.
   - Update PRs preserve existing `author.verified` only while `source.repo` is unchanged (matching `keepVerification()` in `issue-to-config.ts`), and drop `review` only if install/deploy commands changed.
4. **Companion CI Workflow for Direct-PR Verification (`pr-ownership-check.yml`):**
   - Today, `author.verified` is only auto-stamped by `issue-to-pr.yml` and `claim-to-pr.yml`.
   - Phase 3 adds a lightweight workflow on `pull_request` (targeting `dev` when `configs/**` changes) that runs `ownership.ts` against `github.event.pull_request.user.login` and comments/labels `author-verified` when the PR opener owns `source.repo`, giving CLI-submitted PRs full parity with issue-bot submissions.
