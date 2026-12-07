#!/bin/sh
# Official 0xTsoa (zerotsoa) CLI bootstrapper
# Usage:
#   curl -fsSL https://0xtsoa.dev/install.sh | sh
#   ZEROTSOA_VERSION=cli-v0.1.0 ZEROTSOA_INSTALL_DIR="$HOME/.local/bin" sh install.sh
set -eu

REPO="${ZEROTSOA_REPO:-nyharena25/0xTsoa}"
INSTALL_DIR="${ZEROTSOA_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${ZEROTSOA_VERSION:-latest}"
DRY_RUN=0

usage() {
  cat <<'EOF'
0xTsoa (zerotsoa) CLI Installer

Usage:
  curl -fsSL https://0xtsoa.dev/install.sh | sh
  sh install.sh [--dir <path>] [--version <tag>] [--dry-run]

Environment variables:
  ZEROTSOA_INSTALL_DIR   Destination directory (default: $HOME/.local/bin)
  ZEROTSOA_VERSION       Release tag such as cli-v0.1.0 (default: latest)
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

ARCHIVE="zerotsoa-${TARGET}.tar.gz"
if [ "$VERSION" = "latest" ]; then
  BASE_URL="https://github.com/${REPO}/releases/latest/download"
else
  BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
fi

ARCHIVE_URL="${BASE_URL}/${ARCHIVE}"
CHECKSUM_URL="${BASE_URL}/SHA256SUMS"

if [ "$DRY_RUN" -eq 1 ]; then
  printf '[dry-run] Target:    %s\n' "$TARGET"
  printf '[dry-run] Archive:   %s\n' "$ARCHIVE_URL"
  printf '[dry-run] Checksums: %s\n' "$CHECKSUM_URL"
  printf '[dry-run] Install:   %s/zerotsoa\n' "$INSTALL_DIR"
  exit 0
fi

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

TMP_DIR=$(mktemp -d)
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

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

printf '\nInstalled zerotsoa to %s/zerotsoa\n' "$INSTALL_DIR"
case ":$PATH:" in
  *":$INSTALL_DIR:"*)
    printf 'Run zerotsoa to launch the guided terminal interface, or zerotsoa --help for all commands.\n'
    ;;
  *)
    printf '\nAdd %s to your PATH to run zerotsoa directly:\n' "$INSTALL_DIR"
    printf '  export PATH="%s:%s"\n' "$INSTALL_DIR" "\$PATH"
    ;;
esac
