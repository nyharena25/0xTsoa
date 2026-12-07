//! Core pure-Rust engine for `zerotsoa` (0xTsoa CLI).
//!
//! Covers schema validation, install-step linting, command classification,
//! cross-distro package translation, XDG state paths, and transactional safe
//! dotfile deployment (path jail, BLAKE3 CAS snapshots, WAL, atomic rename, rollback).

pub mod commands;
pub mod deploy;
pub mod lint;
pub mod packages;
pub mod paths;
pub mod schema;
