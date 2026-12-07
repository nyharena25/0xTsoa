# Static Registry API v1 & Schema v1.1 Specification

This document specifies the static HTTP contract emitted by Astro at build time for the `zerotsoa` CLI, the additive `deploy` schema extension (`v1.1`), and the cross-distro package translation table—preserving 0xTsoa's zero-database, 100% static architecture and full backwards compatibility with all existing registry entries.

---

## 1. Static Registry API v1 Endpoints

Existing endpoints (`/index.json` and `/configs/<author>/<slug>/install.sh`) remain untouched for current consumers. Astro emits four additional static endpoints under `dist/`:

### 1.1 `GET /api/v1/index.json`
Lightweight, ETag-cacheable catalog consumed by `zerotsoa search`, `zerotsoa info`, `zerotsoa update`, and `zerotsoa publish` (ID collision check).

```json
{
  "apiVersion": 1,
  "registry": "https://0xtsoa.dev",
  "count": 173,
  "entries": [
    {
      "id": "gh0stzk/dotfiles-bspwm",
      "name": "gh0stzk BSPWM Studio",
      "author": {
        "name": "gh0stzk",
        "github": "gh0stzk",
        "verified": false
      },
      "summary": "Legendary BSPWM environment with 18 distinct themes, live switcher and custom Polybar.",
      "license": "MIT",
      "category": "dotfiles",
      "wm": "bspwm",
      "distros": ["arch", "debian", "void", "fedora"],
      "themeStyle": "gruvbox",
      "displayServer": "x11",
      "tags": ["polybar", "rofi", "eww", "multi-theme", "auto-install"],
      "source": {
        "repo": "https://github.com/gh0stzk/dotfiles",
        "ref": "7d3247ce6d8494b52a72c7131777639c02b6c8de"
      },
      "version": null,
      "updatedAt": "2026-10-19",
      "tier": 1,
      "difficulty": "easy",
      "installReviewed": false,
      "votes": 0,
      "stars": 3800,
      "configPath": "/configs/gh0stzk/dotfiles-bspwm/config.json",
      "configSha256": "<64-char-hex>"
    }
  ]
}
```

Design rules:
- Sorted deterministically by `id` (ASCII) so CI and Vercel produce byte-identical outputs.
- Omits volatile wall-clock timestamps inside the JSON body so HTTP `ETag` hashes remain stable across identical builds.
- `zerotsoa` caches it in `~/.cache/0xtsoa/api-v1-index.json` alongside its `ETag` and sends `If-None-Match` on refresh (`304 Not Modified` = instant local hit).

### 1.2 `GET /configs/<author>/<slug>/config.json`
The **pure, canonical, schema-validated configuration JSON** for one entry (exact normalized `ConfigData` matching `schema/config.schema.json`, with `{{ref}}` templates preserved unrendered).
- Keeping this file strictly conformant to `schema/config.schema.json` allows `zerotsoa` to verify both its SHA-256 digest (against `index.json` / `manifest.sha256`) and its schema directly before planning an install.
- Deterministic serialization (2-space JSON + trailing `\n`) ensures CI attestation and Vercel-served bytes are identical.

### 1.3 `GET /api/v1/packages.json`
Static copy of `registry/packages.json` (see [Section 3](#3-cross-distro-package-translation-map)), cached via `ETag` in `~/.cache/0xtsoa/api-v1-packages.json`.

### 1.4 `GET /api/v1/manifest.sha256` (+ Integrity Signature)
Standard `sha256sum`-compatible manifest listing deterministic paths in sorted order:

```text
<sha256>  /api/v1/index.json
<sha256>  /api/v1/packages.json
<sha256>  /configs/0pandadev/awesome-unixporn/config.json
...
```

- Signed during `.github/workflows/attest-installers.yml` (expanded to attest both `install.sh` and `api/v1/manifest.sha256`) using either:
  - Detached Ed25519 / Minisign signature (`/api/v1/manifest.sha256.minisig`, public key embedded in `zerotsoa`, verifiable offline in pure Rust with zero `gh` dependency), **and/or**
  - GitHub Sigstore build provenance bundle.
- `zerotsoa` verifies `manifest.sha256` before trusting any fetched `config.json` or `packages.json` (mismatch exits with code `5`).

---

## 2. Additive Schema v1.1 (`deploy` Block)

All 173 existing entries remain 100% valid without modification. Schema v1.1 adds an **optional** top-level `deploy` object to `configSchema` in [src/lib/schema.ts](../src/lib/schema.ts) and regenerates [schema/config.schema.json](../schema/config.schema.json).

### 2.1 Structure

```json
{
  "deploy": {
    "strategy": "copy",
    "mappings": [
      { "from": "config/hypr", "to": "~/.config/hypr" },
      { "from": "config/waybar", "to": "~/.config/waybar" },
      { "from": "scripts/launch.sh", "to": "~/.local/bin/launch.sh", "executable": true }
    ],
    "packages": {
      "common": ["hyprland", "waybar", "kitty", "rofi"],
      "arch": ["ttf-jetbrains-mono-nerd"],
      "aur": ["hyprpicker"],
      "fedora": ["jetbrains-mono-fonts"],
      "debian": ["fonts-jetbrains-mono"],
      "void": ["font-jetbrains-mono-ttf"],
      "nixos": ["nerd-fonts.jetbrains-mono"]
    },
    "reload": ["hyprctl reload"]
  }
}
```

### 2.2 Validation Rules (Enforced in Zod, JSON Schema & `zerotsoa validate`)

| Field | Constraint |
| :--- | :--- |
| `deploy.strategy` | Optional enum: `"copy"` *(default)* or `"symlink"`. Acts as an author hint; CLI still defaults to copy unless `--link` is passed. |
| `deploy.mappings` | Array of 1–100 items: `{ from, to, executable? }`. |
| `deploy.mappings[].from` | Relative repo path: no leading `/`, no `..`, no shell metacharacters (`*`, `?`, `$`, `` ` ``, `;`, `\|`). Verified against the commit tree at `source.ref` by `validate-configs.ts --network` and `sync-upstream.ts`! |
| `deploy.mappings[].to` | Must start with `~/`, no `..` segments, and must **not** target any protected path (`~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.kube`, `~/.pki`, `~/.password-store`, `~/.config/gh`, `~/.config/0xtsoa`, `~/.local/state/0xtsoa`). |
| `deploy.mappings[].executable` | Optional boolean (`false` default). Sets `+x` (`0755`) on deployed file without needing a separate `chmod +x` exec step. |
| `deploy.packages` | Optional object keyed by `common`, `aur`, or any valid `DISTROS` key (except `any`). Values: arrays of 1–60 package names matching `^[a-zA-Z0-9][a-zA-Z0-9.+_:@/-]{0,79}$`. |
| `deploy.reload` | Optional array of 1–5 session reload commands matching `SESSION_RELOAD_RES` in `src/lib/commands.ts` (never arbitrary shell). |

### 2.3 Relationship Between `deploy` and `install.steps`
- **No duplication required:** When a config provides `deploy` without `install.steps`, `configSchema` accepts it as installable (only `category: "resource"` may omit both `install.steps` and `deploy`).
- **Backwards-compatible web `install.sh`:** `src/lib/install.ts` can synthesize standard `install.sh` steps directly from `deploy` (pinned `git clone` + `checkout {{ref}}`, `pkg_install`/`aur_install`, `oxt_copy`, `oxt_reload`) so web users without `zerotsoa` still get a working attested `install.sh`.
- **Nightly Sync Protection:** `scripts/sync-upstream.ts` inspects both `repoPathsInSteps(data)` and `data.deploy?.mappings.map(m => m.from)` before bumping `source.ref`; if an upstream commit renames or deletes a mapped path, the entry is safely held back.

---

## 3. Cross-Distro Package Translation Map

Stored in `registry/packages.json` and served statically at `/api/v1/packages.json`. Solves the current registry's Arch/AUR skew (`119` Arch/AUR entries vs `1` `apt` and `0` `dnf`).

### 3.1 Format

```json
{
  "version": 1,
  "packages": {
    "ttf-jetbrains-mono-nerd": {
      "arch": ["ttf-jetbrains-mono-nerd"],
      "fedora": ["jetbrains-mono-fonts-all"],
      "debian": ["fonts-jetbrains-mono"],
      "ubuntu": ["fonts-jetbrains-mono"],
      "opensuse": ["jetbrains-mono-fonts"],
      "void": ["font-jetbrains-mono-ttf"],
      "alpine": ["font-jetbrains-mono-nerd"],
      "nixos": ["nerd-fonts.jetbrains-mono"]
    },
    "pipewire-pulse": {
      "arch": ["pipewire-pulse"],
      "fedora": ["pipewire-pulseaudio"],
      "debian": ["pipewire-pulse"],
      "ubuntu": ["pipewire-pulse"],
      "void": ["pipewire"]
    },
    "ags-hyprpanel-git": {
      "aur": ["ags-hyprpanel-git"],
      "fedora": null,
      "debian": null
    }
  }
}
```

Resolution semantics:
- Keys are canonical package names (matching Arch official/AUR names already written in existing `install.steps`).
- Value is an array of strings (supporting 1-to-many splits) or `null` (explicitly unavailable in that distro's official repos).
- Distro inheritance: `endeavouros` / `manjaro` → `arch`; `mint` → `ubuntu` → `debian`.
- Unmapped packages are surfaced as `[unmapped]` in the `--dry-run` plan with the upstream repo URL rather than failing blindly mid-install.

---

## 4. Site, Sitemap & Vercel Integration

1. **Astro Sitemap Filter ([astro.config.mjs](../astro.config.mjs)):** Continue excluding `.json`, `.sh`, `.txt`, and additionally exclude `.sha256` and `.minisig` from `sitemap-0.xml`.
2. **Vercel Headers ([vercel.json](../vercel.json)):**
   - `/api/v1/(.*)` and `/configs/:author/:slug/config.json`: add `X-Robots-Tag: noindex`.
   - `/api/v1/manifest.sha256` and `/api/v1/manifest.sha256.minisig`: `Content-Type: text/plain; charset=utf-8` + `X-Robots-Tag: noindex`.
3. **Config Detail Page UI ([src/pages/configs/[author]/[slug].astro](../src/pages/configs/[author]/[slug].astro)):**
   - **Option A (Recommended — `zerotsoa` CLI):** `zerotsoa install <author>/<slug>` (with `--dry-run` and `zerotsoa rollback` one-liners).
   - **Option B (Zero-install fallback):** Existing attested `curl -fsSLo install.sh ...` workflow.
   - **Option C (Manual):** Existing step-by-step pinned commands.
