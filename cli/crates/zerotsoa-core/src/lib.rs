//! Core pure-Rust engine for `zerotsoa` (0xTsoa CLI).
//!
//! Covers schema validation, install-step linting, command classification,
//! cross-distro package translation, XDG state paths, and transactional safe
//! dotfile deployment (path jail, BLAKE3 CAS snapshots, WAL, atomic rename, rollback).

pub mod archive;
pub mod commands;
pub mod compat;
pub mod deploy;
pub mod executor;
pub mod github;
pub mod lint;
pub mod lockfile;
pub mod packages;
pub mod paths;
pub mod publish;
pub mod registry;
pub mod schema;
pub mod taps;
