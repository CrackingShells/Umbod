//! Cross-project registry: `~/.config/umbod/projects.toml`.
//!
//! `umbod` is normally invoked from inside one project's checkout, where
//! every path is relative to that project's own `__threads__/`. The
//! Project API leaf adds a second, orthogonal notion: a small
//! *registry* of named projects (each just a name → filesystem path)
//! stored once per machine, so a caller can refer to a project by name
//! instead of an absolute path. This module owns that registry's
//! on-disk location, its TOML shape, and load/save.
//!
//! ## Location
//!
//! [`config_dir`] resolves the registry's parent directory, honouring
//! XDG (never the macOS-native `~/Library/Application Support`, which
//! is deliberately NOT used here — see the leaf spec):
//!
//! 1. `$UMBOD_CONFIG_DIR`, taken verbatim (test/CI escape hatch).
//! 2. `$XDG_CONFIG_HOME/umbod`.
//! 3. `<home>/.config/umbod`.
//!
//! ## Shape
//!
//! The registry round-trips as:
//!
//! ```toml
//! [projects.my-project]
//! path = "/abs/or/relative/path"
//! ```
//!
//! A missing `projects.toml` is not an error — [`ProjectRegistry::load`]
//! returns an empty registry so the very first `umbod project add` on a
//! fresh machine works with no separate "init config" step.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

/// The registry file's name under [`config_dir`].
const REGISTRY_FILE_NAME: &str = "projects.toml";

/// One registered project: currently just its filesystem path.
///
/// Kept as a struct (rather than a bare `PathBuf`) so the TOML shape is
/// `[projects.<name>]` + `path = ...` — a table per project — leaving
/// room for future per-project fields without breaking the on-disk
/// format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProjectEntry {
    /// Filesystem path to the project's root (the directory containing
    /// `__threads__/`).
    pub(crate) path: PathBuf,
}

/// The cross-project registry: project name → [`ProjectEntry`].
///
/// Serializes as a single top-level `projects` table so the on-disk
/// shape is `[projects.<name>]` per entry (see the module docs).
/// Backed by a [`BTreeMap`] so [`ProjectRegistry::list`] (added in a
/// later step) and the serialized TOML both enumerate names in a
/// stable, sorted order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProjectRegistry {
    #[serde(default)]
    projects: BTreeMap<String, ProjectEntry>,
}

/// Resolve the directory that holds `projects.toml`.
///
/// Resolution order (first hit wins):
/// 1. `$UMBOD_CONFIG_DIR`, taken verbatim — a test/CI escape hatch that
///    bypasses XDG and `$HOME` entirely.
/// 2. `$XDG_CONFIG_HOME/umbod`.
/// 3. `dirs::home_dir()/.config/umbod` — the XDG default, used even on
///    macOS. `umbod` deliberately does NOT use the macOS-native
///    `~/Library/Application Support` directory `dirs::config_dir()`
///    would resolve to there.
///
/// # Errors
///
/// Returns an error only when none of the above resolve — i.e. neither
/// override env var is set AND [`dirs::home_dir`] cannot determine the
/// current user's home directory.
pub(crate) fn config_dir() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("UMBOD_CONFIG_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(xdg).join("umbod"));
    }
    let home = dirs::home_dir()
        .context("could not resolve the current user's home directory (and neither \
                  `UMBOD_CONFIG_DIR` nor `XDG_CONFIG_HOME` is set)")?;
    Ok(home.join(".config").join("umbod"))
}

/// Full path to the registry file: `<config_dir>/projects.toml`.
fn registry_path() -> Result<PathBuf> {
    Ok(config_dir()?.join(REGISTRY_FILE_NAME))
}

impl ProjectRegistry {
    /// Load the registry from `<config_dir>/projects.toml`.
    ///
    /// A missing file is NOT an error: it loads as an empty registry,
    /// so the first `umbod project add` on a fresh machine needs no
    /// separate initialization step.
    ///
    /// # Errors
    ///
    /// Returns an error if [`config_dir`] cannot be resolved, if the
    /// file exists but cannot be read (permissions, not-a-file, …), or
    /// if its contents do not parse as valid `ProjectRegistry` TOML.
    pub(crate) fn load() -> Result<Self> {
        let path = registry_path()?;
        match std::fs::read_to_string(&path) {
            Ok(contents) => toml::from_str(&contents)
                .with_context(|| format!("failed to parse `{}` as TOML", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("failed to read `{}`", path.display())),
        }
    }

    /// Serialize and atomically write the registry to
    /// `<config_dir>/projects.toml`, creating the config directory if
    /// it does not already exist.
    ///
    /// # Errors
    ///
    /// Returns an error if [`config_dir`] cannot be resolved, if the
    /// directory cannot be created, if serialization fails (not
    /// expected for this closed shape), or if the atomic write (via
    /// [`crate::fs_util::write_atomic`]) fails.
    pub(crate) fn save(&self) -> Result<()> {
        let dir = config_dir()?;
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("failed to create config directory `{}`", dir.display()))?;
        let path = dir.join(REGISTRY_FILE_NAME);
        let serialized = toml::to_string_pretty(self)
            .context("failed to serialize project registry to TOML")?;
        crate::fs_util::write_atomic(&path, serialized.as_bytes())
            .with_context(|| format!("failed to write `{}`", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Serializes every test in this module that mutates process-global
    /// environment variables (`UMBOD_CONFIG_DIR`, `XDG_CONFIG_HOME`).
    /// `std::env::set_var` affects the whole process, and `cargo test`
    /// runs tests in parallel threads by default, so without this guard
    /// two tests picking different config-dir overrides could race and
    /// read each other's value mid-test.
    static ENV_GUARD: Mutex<()> = Mutex::new(());

    #[test]
    fn load_save_round_trip_is_identical() {
        let _guard = ENV_GUARD.lock().unwrap();
        let dir = tempfile::tempdir().expect("tempdir");
        std::env::set_var("UMBOD_CONFIG_DIR", dir.path());

        let mut registry = ProjectRegistry::default();
        registry.projects.insert(
            "alpha".to_owned(),
            ProjectEntry {
                path: PathBuf::from("/tmp/alpha-project"),
            },
        );
        registry.projects.insert(
            "beta".to_owned(),
            ProjectEntry {
                path: PathBuf::from("/tmp/beta-project"),
            },
        );

        registry.save().expect("save");
        let reloaded = ProjectRegistry::load().expect("load");
        assert_eq!(reloaded, registry, "round-tripped registry must read back identically");

        std::env::remove_var("UMBOD_CONFIG_DIR");
    }

    #[test]
    fn load_missing_file_yields_empty_registry_not_an_error() {
        let _guard = ENV_GUARD.lock().unwrap();
        let dir = tempfile::tempdir().expect("tempdir");
        // Deliberately do NOT write `projects.toml` under this fresh
        // tempdir before loading.
        std::env::set_var("UMBOD_CONFIG_DIR", dir.path());

        let registry = ProjectRegistry::load().expect("missing file must not be an error");
        assert_eq!(registry, ProjectRegistry::default());

        std::env::remove_var("UMBOD_CONFIG_DIR");
    }
}
