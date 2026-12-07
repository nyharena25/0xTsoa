# Safe Dotfile Deployment Specification

This document defines the transactional filesystem, backup, conflict-resolution, and rollback engine used by `zerotsoa install`, `zerotsoa update`, `zerotsoa switch`, `zerotsoa remove`, and `zerotsoa rollback`.

It builds directly on the guarantees established in [src/lib/installer-runtime.sh](../src/lib/installer-runtime.sh) while eliminating Bash-level hazards (non-atomic copies, symlink-escape string checks, interrupted half-writes, and missing drift tracking).

---

## 1. Non-Negotiable Safety Invariants

Every deployment operation executed by `zerotsoa` must enforce these invariants before modifying a single byte:

1. **No Root Execution:** `zerotsoa` refuses to start any deployment when `geteuid() == 0` (exit code `1`). Root privileges are requested **only** via `sudo`/`doas` for individual package-manager installs or explicitly approved `[system]` actions—never for writing files in `$HOME`.
2. **Dry-Run Purity (`--dry-run` / `-n`):** Performs zero filesystem writes inside `$HOME`, zero state mutations, zero package installations, and zero `sudo`/`doas` invocations.
3. **Canonical `$HOME` Path Jail:**
   - Every dotfile target path is resolved by expanding `~` / `$HOME`, rejecting any `..` segments, and canonicalizing the **deepest existing ancestor directory** via `fs::canonicalize()` (without following a leaf symlink).
   - The canonical ancestor **must** satisfy `canonical_ancestor.starts_with(canonical_home)` and `target != canonical_home`.
   - This defeats intermediate symlink escapes (e.g., `~/.config/foo -> /etc`) that bypass string-prefix checks.
4. **Protected-Path Denylist:** Dotfile deployment hard-refuses targets inside security-sensitive directories unless `--allow-sensitive` is explicitly passed:
   - `~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.kube`, `~/.pki`, `~/.password-store`, `~/.config/gh`, `~/.config/0xtsoa`, `~/.local/state/0xtsoa`.
5. **Tarball Extraction Safety (Zip-Slip & Special-File Guard):**
   - When unpacking pinned `.tar.gz` archives into `~/.local/share/0xtsoa/packages/<author>/<slug>/<sha>/`, reject any archive entry containing `..`, absolute paths, block/char devices, FIFOs, setuid/setgid bits, or symlinks whose resolved target escapes the package root.
6. **Verified Pre-Image Backup Before Every Write:** No existing path is overwritten or replaced until its pre-image blob is stored in the Content-Addressed Store (CAS) and verified by recomputing its **BLAKE3** digest. Any backup or verification error aborts the transaction immediately (exit code `5`).

---

## 2. Deployment Strategies: Copy Mode (Default) vs Symlink Mode (`--link`)

| Aspect | Copy Mode *(Default)* | Symlink Mode (`--link`) |
| :--- | :--- | :--- |
| **Mechanism** | Copies files from `~/.local/share/0xtsoa/packages/<author>/<slug>/<sha>/` into `$HOME`. | Atomically symlinks target paths into the immutable package store. |
| **User Customization** | Users edit files in `$HOME` freely; `zerotsoa diff` detects local edits by comparing live BLAKE3 hashes against `lock.toml`. | Package store is read-only (`0444`/`0555`); avoids accidental edits to shared store blobs. |
| **Upgrades (`zerotsoa update`)** | Performs a 3-way diff/merge (`base_store_blob` vs `live_home_file` vs `new_store_blob`) using `similar`. | Swaps symlinks atomically to the new `<sha>` store directory. |
| **App Compatibility** | **100%** — works with apps that rewrite config files in place (GTK, dconf, editors). | High; ideal for read-only asset packs (icons, cursors, themes) and instant `zerotsoa switch` profiles. |

Default policy:
- `zerotsoa install` defaults to **Copy Mode** (even if an entry suggests `deploy.strategy: "symlink"`, unless the user passes `--link` or configures `default_strategy = "symlink"` in `~/.config/0xtsoa/config.toml`).
- `zerotsoa switch` works in both modes; in Copy Mode it snapshots local edits into a transaction before swapping files.

---

## 3. Three-Tier Compatibility Model

Because the 173 existing registry entries span declarative file copies, structured shell commands, and opaque upstream installer scripts, `zerotsoa` classifies every installable entry into one of three execution tiers and prints the tier clearly in the pre-flight plan:

### Tier 1 — Native Declarative (Zero Shell Execution)
- **Applies to:** Entries declaring the additive `deploy` block ([REGISTRY-API-V1.md](./REGISTRY-API-V1.md#2-additive-schema-v11-deploy-block)) and existing `install.steps` entries composed strictly of `package`, `clone` (`source.repo` at `{{ref}}`), `copy`, `append`, `reload`, and `note` actions.
- **Execution:** 100% pure Rust (tarball fetch → CAS snapshot → atomic `rename(2)` → package install → best-effort reload). Zero `sh`/`bash` evaluation.
- **Capabilities:** Exact file-level dry-run diffs, drift tracking, 3-way merge updates, instant profile switching, and complete reversible uninstall.

### Tier 2 — Structured Hybrid (`install.steps` Interpreter)
- **Applies to:** Existing `install.steps` entries that also include reviewed `exec` (e.g., `gsettings set`, `chmod +x`, `fc-cache`) or `system` (`sudo ...`) commands.
- **Execution:** `zerotsoa-core` ports the action classifier from [src/lib/commands.ts](../src/lib/commands.ts) (verified by shared fixtures in `tests/fixtures/command-classify-cases.json`).
  - `clone` / `copy` / `append` / `package` / `reload` actions run natively through the Rust transactional engine.
  - `exec` and `system` commands are displayed verbatim in the plan, require explicit user confirmation, are recorded in the transaction WAL as non-reversible side effects, and execute via `std::process::Command` without shell piping surprises.

### Tier 3 — Opaque Upstream Installers
- **Applies to:** Entries whose steps run an upstream installer (`./install.sh`, `./setup install`, `bash setup`, `make install`, or `install.script`).
- **Execution:**
  1. Clearly labeled `[Tier 3: Upstream Script]` in the plan.
  2. Offers viewing the pinned script in a pager (`less` / built-in viewer) before confirmation.
  3. Automatically snapshots all 42 `UPSTREAM_BACKUP_PATHS` (matching [src/lib/install.ts](../src/lib/install.ts)) **plus** any existing directories directly inside `~/.config/` that exist before the run into the CAS store.
  4. Runs the pinned upstream installer inside the unpacked package directory (never from an unpinned URL; `install.script` is SHA-256 verified before execution).
  5. **Optional Phase-2 Sandbox Preview (`--sandbox-preview`):** When `bwrap` (bubblewrap) is present on the host, executes the upstream script inside an isolated copy-on-write fake `$HOME` (`--unshare-net` optional, read-only `/usr`) and displays the exact diff of files the installer would create or modify before touching the real `$HOME`.

*(Entries with `category: "resource"` or `xdg-open ...#readme` steps are reported as `manual` tier: `zerotsoa` fetches the pinned source if applicable and displays the upstream guide/README without altering `$HOME`.)*

---

## 4. Transactional Engine: CAS Store, WAL & Atomic Writes

### 4.1 On-Disk State Layout (`$XDG_STATE_HOME/0xtsoa/`)

```text
~/.local/state/0xtsoa/
├── lock.toml                  # Current installed setups & managed file digests
├── store/
│   └── <blake3-hex>           # Deduplicated pre-image & deployed file blobs
├── tx/
│   └── <tx-id>.json           # Write-Ahead Journal (WAL) per transaction
├── undone/
│   └── <tx-id>/               # Files moved aside during rollback (enables undo-of-rollback)
└── backups/                   # Legacy install.sh backups (<slug>/<ts>/manifest.tsv)
```

### 4.2 Transaction WAL Format (`tx/<tx-id>.json`)

`<tx-id>` uses UTC timestamp + 4-char random hex: `20261207T180000Z-a3f9`.

```json
{
  "version": 1,
  "id": "20261207T180000Z-a3f9",
  "entry": "gh0stzk/dotfiles-bspwm",
  "ref": "7d3247ce6d8494b52a72c7131777639c02b6c8de",
  "action": "install",
  "strategy": "copy",
  "tier": 1,
  "status": "committed",
  "started_at": "2026-12-07T18:00:00Z",
  "finished_at": "2026-12-07T18:00:04Z",
  "operations": [
    {
      "path": "/home/user/.config/bspwm/bspwmrc",
      "kind": "replace_file",
      "before": { "type": "file", "blake3": "...", "mode": 493 },
      "after":  { "type": "file", "blake3": "...", "mode": 493 },
      "applied": true
    },
    {
      "path": "/home/user/.config/polybar/config.ini",
      "kind": "create_file",
      "before": null,
      "after":  { "type": "file", "blake3": "...", "mode": 420 },
      "applied": true
    }
  ],
  "packages_added": ["bspwm", "polybar", "rofi"],
  "system_commands": [],
  "exec_commands": []
}
```

Valid `status` transitions: `preparing` → `applying` → `committed` (or `failed` / `rolled_back`).

### 4.3 Atomic Write & Replacement Protocol

For every planned file write:
1. Ensure parent directories exist (recording any newly created directories in the WAL).
2. Write the new payload to a sibling temporary file `.zerotsoa.tmp.<rand>` in the **same directory as the destination** (guarantees same mountpoint so `rename(2)` never fails with `EXDEV`).
3. Apply the target POSIX permissions (`chmod`).
4. Flush to disk (`File::sync_all()`).
5. Atomically swap into place via `fs::rename(temp_path, target_path)`.
6. For `--link` mode: create temporary symlink `.zerotsoa.tmp.<rand>` in the same directory and atomically `fs::rename()` it over `target_path`.
7. Mark `applied: true` in the WAL (written atomically via temp file + `rename(2)`).

### 4.4 Crash Recovery & Reversible Rollback

- **Interrupted Run Detection:** If `zerotsoa` starts and finds any `tx/*.json` with `status == "preparing"` or `"applying"`, it warns the user and offers `zerotsoa rollback --recover`, which unwinds every `applied: true` operation in reverse order.
- **Standard Rollback (`zerotsoa rollback [tx-id]`):**
  1. Defaults to the most recent `committed` transaction (or reads the latest legacy `backups/<slug>/<ts>/manifest.tsv` if no v1 WAL exists for that entry).
  2. Shows the full restore plan (`[restore]`, `[remove -> undone/]`, `[kept: packages]`, `[kept: system]`) and asks for confirmation (unless `--yes`).
  3. Moves current files at each affected path into `undone/<tx-id>/` first (so a rollback itself can be undone).
  4. Restores `before` blobs from `store/<blake3>` with original POSIX modes/symlink targets using atomic `rename(2)`.
  5. Marks the transaction `rolled_back`, updates `lock.toml`, and prints the distro-specific command to remove any `packages_added`.

### 4.5 Local Lockfile (`lock.toml`)

```toml
version = 1

[entries."gh0stzk/dotfiles-bspwm"]
repo = "https://github.com/gh0stzk/dotfiles"
ref = "7d3247ce6d8494b52a72c7131777639c02b6c8de"
version = ""
tier = 1
strategy = "copy"
installed_at = "2026-12-07T18:00:04Z"
last_tx = "20261207T180000Z-a3f9"
packages_added = ["bspwm", "polybar", "rofi"]

[entries."gh0stzk/dotfiles-bspwm".files]
".config/bspwm/bspwmrc" = { blake3 = "...", mode = 493, kind = "file" }
".config/polybar/config.ini" = { blake3 = "...", mode = 420, kind = "file" }
```

`lock.toml` powers `zerotsoa status`, `zerotsoa diff`, `zerotsoa update`, `zerotsoa switch`, and `zerotsoa bundle export`.

---

## 5. Interactive Conflict Resolution

When a target path already exists and differs from the incoming file:

- **Default interactive mode (TTY):** Prompts per conflicting file:
  - `[k]` **Keep yours** *(default)* — skips file, records as kept in summary
  - `[r]` **Replace** — backs up current file to CAS, then atomically writes new file
  - `[d]` **Diff** — displays colored unified diff via `similar` (paged if > 200 lines) and re-prompts
  - `[a]` **Replace all remaining** — switches remaining conflicts in this run to Replace (still backed up first)
  - `[s]` **Skip all remaining** — keeps all remaining conflicting files
- **Non-interactive (`--yes` / `OXTSOA_YES=1`):** Conflicting files are **kept** unless `--force` is also passed (preserving `installer-runtime.sh`'s fail-safe guarantee).
- **`--force`:** Replaces conflicting files (still backed up and BLAKE3-verified first) and proceeds past unavailable/unmapped packages.

---

## 6. Cross-Distro Package Handling

1. Detects host distro from `/etc/os-release` (`ID` and `ID_LIKE`) and available package manager in order: `pacman`, `apt-get`, `dnf`, `zypper`, `xbps-install`, `apk`, `emerge`, `nix-env` (plus `paru`/`yay` for Arch AUR).
2. Resolves each package name via:
   - Entry-specific `deploy.packages.<distro>` (if present), then
   - Registry translation map `/api/v1/packages.json` ([REGISTRY-API-V1.md](./REGISTRY-API-V1.md#3-cross-distro-package-translation-map)), then
   - Raw package name fallback.
3. Queries already-installed packages read-only without `sudo` (`pacman -Q`, `dpkg -s`, `rpm -q`, `xbps-query`, `apk info -e`) so only missing packages are planned.
4. On NixOS (`nix-env`), never runs imperative installs—prints the declarative `environment.systemPackages` list and continues dotfile deployment.
5. With `--skip-packages`, skips all package actions cleanly (useful for immutable distros, NixOS, and Dotfiles-only workflows).
