#!/bin/sh
# Official 0xTsoa (zerotsoa) CLI bootstrapper [BETA]
# Usage:
#   curl -fsSL https://0xtsoa.dev/install.sh | sh
#   ZEROTSOA_VERSION=cli-v0.1.0-beta.1 ZEROTSOA_INSTALL_DIR="$HOME/.local/bin" sh install.sh
set -eu

REPO="${ZEROTSOA_REPO:-nyharena25/0xTsoa}"
INSTALL_DIR="${ZEROTSOA_INSTALL_DIR:-$HOME/.local/bin}"
DEFAULT_BETA_TAG="cli-v0.1.0-beta.1"
VERSION="${ZEROTSOA_VERSION:-latest}"
DRY_RUN=0

usage() {
  cat <<EOF
0xTsoa (zerotsoa) CLI Installer [BETA]

Usage:
  curl -fsSL https://0xtsoa.dev/install.sh | sh
  sh install.sh [--dir <path>] [--version <tag>] [--dry-run]

Environment variables:
  ZEROTSOA_INSTALL_DIR   Destination directory (default: \$HOME/.local/bin)
  ZEROTSOA_VERSION       Release tag such as ${DEFAULT_BETA_TAG} (default: latest cli-v* release)
  ZEROTSOA_REPO          GitHub repository (default: nyharena25/0xTsoa)
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --dry-run|-n)
      DRY_RUN=1
      shift
      ;;
    --dir)
      shift
      INSTALL_DIR="${1:?--dir requires a path}"
      shift
      ;;
    --version)
      shift
      VERSION="${1:?--version requires a tag}"
      shift
      ;;
    *)
      printf 'Error: unknown option: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

OS=$(uname -s)
if [ "$OS" != "Linux" ]; then
  printf 'Error: zerotsoa prebuilt binaries target Linux (detected: %s).\n' "$OS" >&2
  printf 'Build from source instead: cargo build --manifest-path cli/Cargo.toml --release\n' >&2
  exit 1
fi

ARCH=$(uname -m)
case "$ARCH" in
  x86_64|amd64)
    TARGET="x86_64-unknown-linux-musl"
    ;;
  aarch64|arm64)
    TARGET="aarch64-unknown-linux-musl"
    ;;
  *)
    printf 'Error: unsupported architecture: %s\n' "$ARCH" >&2
    exit 1
    ;;
esac

fetch_stdout() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO- "$1"
  else
    return 1
  fi
}

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1"
  else
    printf 'Error: neither curl nor wget is installed.\n' >&2
    exit 1
  fi
}

# Resolve the newest cli-v* release tag (including beta pre-releases) when VERSION=latest.
# GitHub's /releases/latest skips pre-releases and may point to web registry tags (v0.2.0).
if [ "$VERSION" = "latest" ]; then
  API_URL="https://api.github.com/repos/${REPO}/releases?per_page=20"
  RESOLVED=$(fetch_stdout "$API_URL" 2>/dev/null \
    | grep -o '"tag_name"[[:space:]]*:[[:space:]]*"cli-v[^"]*"' \
    | head -n 1 \
    | sed 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/' || true)
  if [ -n "$RESOLVED" ]; then
    VERSION="$RESOLVED"
  else
    VERSION="$DEFAULT_BETA_TAG"
  fi
fi

ARCHIVE="zerotsoa-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
ARCHIVE_URL="${BASE_URL}/${ARCHIVE}"
CHECKSUM_URL="${BASE_URL}/SHA256SUMS"

CHANNEL_LABEL=""
case "$VERSION" in
  *-alpha*|*-beta*|*-rc*)
    CHANNEL_LABEL=" [BETA]"
    ;;
esac

if [ "$DRY_RUN" -eq 1 ]; then
  printf '[dry-run] Release:   %s%s\n' "$VERSION" "$CHANNEL_LABEL"
  printf '[dry-run] Target:    %s\n' "$TARGET"
  printf '[dry-run] Archive:   %s\n' "$ARCHIVE_URL"
  printf '[dry-run] Checksums: %s\n' "$CHECKSUM_URL"
  printf '[dry-run] Install:   %s/zerotsoa\n' "$INSTALL_DIR"
  exit 0
fi

TMP_DIR=$(mktemp -d)
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

printf '0xTsoa (zerotsoa) CLI Installer%s — %s (%s)\n' "$CHANNEL_LABEL" "$VERSION" "$TARGET"
printf 'Downloading %s ...\n' "$ARCHIVE_URL"
if ! fetch "$ARCHIVE_URL" "$TMP_DIR/$ARCHIVE"; then
  printf '\nError: failed to download %s.\n' "$ARCHIVE_URL" >&2
  printf 'Check your internet connection or build from source:\n' >&2
  printf '  git clone https://github.com/%s.git && cd 0xTsoa && cargo build --manifest-path cli/Cargo.toml --release\n' "$REPO" >&2
  exit 1
fi

printf 'Verifying SHA-256 checksum ...\n'
if ! fetch "$CHECKSUM_URL" "$TMP_DIR/SHA256SUMS"; then
  printf 'Error: failed to download SHA256SUMS from %s (refusing unverified install).\n' "$CHECKSUM_URL" >&2
  exit 1
fi

EXPECTED=$(grep "  ${ARCHIVE}\$" "$TMP_DIR/SHA256SUMS" | awk '{print $1}' | head -n 1 || true)
if [ -z "$EXPECTED" ]; then
  printf 'Error: %s not listed in SHA256SUMS.\n' "$ARCHIVE" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL=$(sha256sum "$TMP_DIR/$ARCHIVE" | awk '{print $1}')
elif command -v shasum >/dev/null 2>&1; then
  ACTUAL=$(shasum -a 256 "$TMP_DIR/$ARCHIVE" | awk '{print $1}')
else
  printf 'Error: neither sha256sum nor shasum is installed to verify integrity.\n' >&2
  exit 1
fi

if [ "$ACTUAL" != "$EXPECTED" ]; then
  printf 'Error: SHA-256 checksum mismatch for %s!\n  expected: %s\n  actual:   %s\n' "$ARCHIVE" "$EXPECTED" "$ACTUAL" >&2
  exit 1
fi

tar -xzf "$TMP_DIR/$ARCHIVE" -C "$TMP_DIR"
mkdir -p "$INSTALL_DIR"
install -m 0755 "$TMP_DIR/zerotsoa" "$INSTALL_DIR/zerotsoa"

printf '\nInstalled %s (%s) to %s/zerotsoa\n' "$("$INSTALL_DIR/zerotsoa" --version 2>/dev/null || printf 'zerotsoa %s' "$VERSION")" "$TARGET" "$INSTALL_DIR"
if [ -n "$CHANNEL_LABEL" ]; then
  printf 'Channel: Public Beta — report feedback at https://github.com/%s/issues\n' "$REPO"
fi
case ":$PATH:" in
  *":$INSTALL_DIR:"*)
    printf 'Run `zerotsoa` to launch the guided terminal interface, or `zerotsoa --help` for all commands.\n'
    ;;
  *)
    printf '\nAdd %s to your PATH to run zerotsoa directly:\n' "$INSTALL_DIR"
    printf '  export PATH="%s:%s"\n' "$INSTALL_DIR" "\$PATH"
    ;;
esac
