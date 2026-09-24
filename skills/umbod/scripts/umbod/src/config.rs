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

use crate::ux::error::UmbodError;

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

impl ProjectEntry {
    /// Resolve this entry's `path` to an absolute filesystem path.
    ///
    /// [`ProjectRegistry::add`] / [`ProjectRegistry::reassign`] always
    /// absolutize before persisting, but nothing stops a hand-edited
    /// `projects.toml` from storing a relative path anyway. An absolute
    /// `path` is returned as-is; a relative one is joined onto
    /// [`config_dir`] — the directory holding `projects.toml` itself —
    /// deliberately NOT the caller's cwd, mirroring
    /// `main::resolve_project_root`'s `--project` anchor (see that
    /// function's doc comment for why cwd-anchoring would defeat
    /// `--project`'s location-independence).
    ///
    /// # Errors
    ///
    /// Returns an error only when `path` is relative and [`config_dir`]
    /// cannot be resolved.
    pub(crate) fn resolved_path(&self) -> Result<PathBuf> {
        if self.path.is_absolute() {
            Ok(self.path.clone())
        } else {
            Ok(config_dir()?.join(&self.path))
        }
    }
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
/// An override that is *set but empty* (e.g. `export XDG_CONFIG_HOME=` in
/// a broken profile, or an empty container `ENV`) is treated as **unset**
/// and falls through to the next tier — never as a meaningful empty path.
/// Taking `""` verbatim would resolve the registry to a bare relative
/// path under the current directory and silently write it there,
/// mis-rooting every later `--project` lookup with no diagnostic.
///
/// # Errors
///
/// Returns an error only when none of the above resolve — i.e. neither
/// override env var is set to a non-empty value AND [`dirs::home_dir`]
/// cannot determine the current user's home directory.
pub(crate) fn config_dir() -> Result<PathBuf> {
    if let Some(dir) = non_empty_env("UMBOD_CONFIG_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if let Some(xdg) = non_empty_env("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(xdg).join("umbod"));
    }
    let home = dirs::home_dir()
        .context("could not resolve the current user's home directory (and neither \
                  `UMBOD_CONFIG_DIR` nor `XDG_CONFIG_HOME` is set)")?;
    Ok(home.join(".config").join("umbod"))
}

/// Read an environment variable, treating a set-but-empty value as absent.
///
/// `std::env::var` returns `Ok("")` for a variable that is set to the
/// empty string; for the config-dir precedence chain an empty value must
/// behave exactly like "unset" so resolution falls through to the next
/// tier instead of yielding a bogus relative path.
fn non_empty_env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// Full path to the registry file: `<config_dir>/projects.toml`.
fn registry_path() -> Result<PathBuf> {
    Ok(config_dir()?.join(REGISTRY_FILE_NAME))
}

// `add`/`reassign` (below) each validate their caller-supplied path in
// two tiers before storing it:
//
// 1. `crate::paths::require_existing_dir` — absolutizes (never
//    canonicalizes; a registered project's path is stored exactly as
//    the caller meant, just made absolute) and requires the result to
//    exist as a directory. A failure here maps to
//    `UmbodError::NotFound`.
// 2. `crate::topics::is_umbod_project` — the resolved directory must
//    contain a `__threads__/` subdirectory. A failure here maps to
//    `UmbodError::InvalidArgument`, since the path DID resolve to a
//    real directory — it's just not a project umbod recognizes.
//
// This replaces the former `absolutize_if_relative` helper, which
// absolutized a relative path with no existence or project check at
// all — a nonexistent or bogus path was silently accepted and
// persisted to the registry.

/// Typed failure modes for [`ProjectRegistry`]'s CRUD operations.
///
/// Module-local error carrying the detail needed for a good message
/// (e.g. the full sorted list of known project names on a
/// missing-name mutation); mirrors [`crate::matcher::TopicMatchError`]
/// in shape. Converts into [`UmbodError`] via [`From`] below so any
/// future `umbod project` command handler gets a stable error code
/// for free.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ConfigError {
    /// `add` or `rename` targeted a name that is already registered.
    #[error("project `{0}` already exists; pick a different name or `umbod project reassign` it")]
    AlreadyExists(String),
    /// `remove` / `rename` / `reassign` named a project that is not in
    /// the registry. `known` lists every currently registered name, in
    /// sorted order, so the caller can see what IS available.
    #[error("no project named `{name}` (known projects: {known:?})")]
    NotFound {
        /// The name the caller passed that was not found.
        name: String,
        /// Every currently registered project name, sorted.
        known: Vec<String>,
    },
}

impl From<ConfigError> for UmbodError {
    fn from(err: ConfigError) -> Self {
        match err {
            ConfigError::AlreadyExists(_) => UmbodError::Conflict(err.to_string()),
            ConfigError::NotFound { .. } => UmbodError::NotFound(err.to_string()),
        }
    }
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

    /// Register a new project. `name` must pass
    /// [`crate::matcher::validate_slug`] (the same alphabet topic slugs
    /// use); `path` is absolutized (never canonicalized) when it is
    /// relative, must exist as a directory, and must look like an
    /// umbod project — see the two-tier validation note above this
    /// `impl` block.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::AlreadyExists`] (via [`UmbodError`]) if
    /// `name` is already registered, the slug-validation error if
    /// `name` fails [`crate::matcher::validate_slug`],
    /// [`UmbodError::NotFound`] if `path` does not resolve to an
    /// existing directory, or [`UmbodError::InvalidArgument`] if it
    /// resolves to a real directory that is not an umbod project (no
    /// `__threads__/`).
    pub(crate) fn add(&mut self, name: &str, path: PathBuf) -> Result<()> {
        crate::matcher::validate_slug(name)?;
        if self.projects.contains_key(name) {
            return Err(UmbodError::from(ConfigError::AlreadyExists(name.to_owned())).into());
        }
        let path = crate::paths::require_existing_dir(&path)
            .map_err(|e| UmbodError::NotFound(e.to_string()))?;
        if !crate::topics::is_umbod_project(&path) {
            return Err(UmbodError::InvalidArgument(format!(
                "`{}` is not an umbod project (no __threads__/ found); run `umbod init` there first",
                path.display()
            ))
            .into());
        }
        self.projects.insert(name.to_owned(), ProjectEntry { path });
        Ok(())
    }

    /// Unregister `name`.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::NotFound`] (via [`UmbodError`]) if `name`
    /// is not registered.
    pub(crate) fn remove(&mut self, name: &str) -> Result<()> {
        self.require_known(name)?;
        self.projects.remove(name);
        Ok(())
    }

    /// Rename a registered project from `old` to `new`, preserving its
    /// path unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::NotFound`] if `old` is not registered,
    /// the slug-validation error if `new` fails
    /// [`crate::matcher::validate_slug`], or
    /// [`ConfigError::AlreadyExists`] if `new` is already registered
    /// (both surfaced via [`UmbodError`]).
    pub(crate) fn rename(&mut self, old: &str, new: &str) -> Result<()> {
        self.require_known(old)?;
        crate::matcher::validate_slug(new)?;
        if self.projects.contains_key(new) {
            return Err(UmbodError::from(ConfigError::AlreadyExists(new.to_owned())).into());
        }
        // `require_known` above guarantees `old` is present.
        let entry = self
            .projects
            .remove(old)
            .expect("require_known just confirmed `old` is present");
        self.projects.insert(new.to_owned(), entry);
        Ok(())
    }

    /// Change the registered path for `name`, leaving the name itself
    /// unchanged. `path` is absolutized (never canonicalized), must
    /// exist as a directory, and must look like an umbod project,
    /// exactly like [`ProjectRegistry::add`].
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::NotFound`] (via [`UmbodError`]) if `name`
    /// is not registered, [`UmbodError::NotFound`] if `path` does not
    /// resolve to an existing directory, or
    /// [`UmbodError::InvalidArgument`] if it resolves to a real
    /// directory that is not an umbod project (no `__threads__/`).
    pub(crate) fn reassign(&mut self, name: &str, path: PathBuf) -> Result<()> {
        self.require_known(name)?;
        let path = crate::paths::require_existing_dir(&path)
            .map_err(|e| UmbodError::NotFound(e.to_string()))?;
        if !crate::topics::is_umbod_project(&path) {
            return Err(UmbodError::InvalidArgument(format!(
                "`{}` is not an umbod project (no __threads__/ found); run `umbod init` there first",
                path.display()
            ))
            .into());
        }
        // `require_known` above guarantees `name` is present.
        self.projects
            .get_mut(name)
            .expect("require_known just confirmed `name` is present")
            .path = path;
        Ok(())
    }

    /// Look up a registered project by name.
    #[must_use]
    pub(crate) fn get(&self, name: &str) -> Option<&ProjectEntry> {
        self.projects.get(name)
    }

    /// Enumerate every registered project, in sorted name order (the
    /// backing [`BTreeMap`]'s natural iteration order).
    pub(crate) fn list(&self) -> impl Iterator<Item = (&str, &ProjectEntry)> {
        self.projects.iter().map(|(name, entry)| (name.as_str(), entry))
    }

    /// Refuse (via [`ConfigError::NotFound`]) unless `name` is
    /// currently registered. Shared guard for the three mutations
    /// (`remove`, `rename`'s `old`, `reassign`) that require an
    /// existing name.
    fn require_known(&self, name: &str) -> Result<()> {
        if self.projects.contains_key(name) {
            return Ok(());
        }
        let known: Vec<String> = self.projects.keys().cloned().collect();
        Err(UmbodError::from(ConfigError::NotFound {
            name: name.to_owned(),
            known,
        })
        .into())
    }
}

/// Serializes every test in this crate — not just this module's own —
/// that mutates the process-global `UMBOD_CONFIG_DIR` / `XDG_CONFIG_HOME`
/// / `HOME` environment variables. `std::env::set_var` affects the whole
/// process, and `cargo test` runs a binary's tests across multiple
/// threads by default, so any two tests picking different overrides
/// without a *shared* guard could race and read each other's value
/// mid-test.
///
/// `main::resolve_project_root_tests` (root_resolution's `--project`
/// coverage) also mutates `UMBOD_CONFIG_DIR` — via
/// [`ProjectRegistry::load`]/[`ProjectRegistry::save`], the same paths
/// this module's own tests exercise — and both module's tests compile
/// into the *same* `umbod` bin-target test binary (`main.rs` declares
/// `mod config;`), so a second, independent `Mutex` there would not
/// actually serialize against this one; they must lock the same
/// instance. Exposed as `pub(crate)` for exactly that cross-module
/// sharing.
#[cfg(test)]
pub(crate) static ENV_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// Snapshots the current value of each name in `vars` on
    /// construction and restores it (set back, or removed if it was
    /// unset) on drop — including on an early return via `?` or a
    /// panicking assertion. Every test that touches
    /// `UMBOD_CONFIG_DIR` / `XDG_CONFIG_HOME` / `HOME` should hold one
    /// of these (in addition to locking [`ENV_GUARD`]) so it cannot
    /// leak its overrides into a sibling test.
    struct EnvVarScope {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl EnvVarScope {
        fn new(vars: &[&'static str]) -> Self {
            let saved = vars.iter().map(|&k| (k, std::env::var_os(k))).collect();
            Self { saved }
        }
    }

    impl Drop for EnvVarScope {
        fn drop(&mut self) {
            for (k, v) in &self.saved {
                match v {
                    Some(val) => std::env::set_var(k, val),
                    None => std::env::remove_var(k),
                }
            }
        }
    }

    const CONFIG_ENV_VARS: [&str; 3] = ["UMBOD_CONFIG_DIR", "XDG_CONFIG_HOME", "HOME"];

    #[test]
    fn load_save_round_trip_is_identical() {
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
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
    }

    #[test]
    fn load_save_round_trip_is_byte_stable_across_repeated_saves() {
        // Re-saving an unchanged registry must produce byte-identical
        // TOML each time — no incidental non-determinism (e.g. from
        // hash-map iteration order; `BTreeMap` rules that out, but this
        // pins the behaviour so a future backing-collection swap would
        // be caught here).
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
        let dir = tempfile::tempdir().expect("tempdir");
        std::env::set_var("UMBOD_CONFIG_DIR", dir.path());

        let alpha_dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(alpha_dir.path().join(crate::topics::THREADS_DIR))
            .expect("mkdir __threads__");
        let beta_dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(beta_dir.path().join(crate::topics::THREADS_DIR))
            .expect("mkdir __threads__");

        let mut registry = ProjectRegistry::default();
        registry.add("alpha", alpha_dir.path().to_path_buf()).expect("add");
        registry.add("beta", beta_dir.path().to_path_buf()).expect("add");

        registry.save().expect("first save");
        let first_bytes = std::fs::read(dir.path().join(REGISTRY_FILE_NAME)).expect("read first");
        registry.save().expect("second save");
        let second_bytes = std::fs::read(dir.path().join(REGISTRY_FILE_NAME)).expect("read second");
        assert_eq!(first_bytes, second_bytes, "re-saving an unchanged registry must be byte-stable");
    }

    #[test]
    fn load_missing_file_yields_empty_registry_not_an_error() {
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
        let dir = tempfile::tempdir().expect("tempdir");
        // Deliberately do NOT write `projects.toml` under this fresh
        // tempdir before loading.
        std::env::set_var("UMBOD_CONFIG_DIR", dir.path());

        let registry = ProjectRegistry::load().expect("missing file must not be an error");
        assert_eq!(registry, ProjectRegistry::default());
    }

    // --- config_dir resolution precedence -----------------------------

    #[test]
    fn config_dir_override_wins_over_xdg_and_home() {
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
        std::env::set_var("UMBOD_CONFIG_DIR", "/override/dir");
        std::env::set_var("XDG_CONFIG_HOME", "/xdg/dir");
        std::env::set_var("HOME", "/home/dir");

        assert_eq!(config_dir().unwrap(), PathBuf::from("/override/dir"));
    }

    #[test]
    fn config_dir_falls_back_to_xdg_when_no_override() {
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
        std::env::remove_var("UMBOD_CONFIG_DIR");
        std::env::set_var("XDG_CONFIG_HOME", "/xdg/dir");
        std::env::set_var("HOME", "/home/dir");

        assert_eq!(config_dir().unwrap(), PathBuf::from("/xdg/dir/umbod"));
    }

    #[test]
    fn config_dir_falls_back_to_home_dot_config_umbod_when_neither_override_nor_xdg_set() {
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
        std::env::remove_var("UMBOD_CONFIG_DIR");
        std::env::remove_var("XDG_CONFIG_HOME");
        std::env::set_var("HOME", "/home/dir");

        assert_eq!(config_dir().unwrap(), PathBuf::from("/home/dir/.config/umbod"));
    }

    #[test]
    fn config_dir_treats_empty_override_as_unset_and_falls_through() {
        // A set-but-empty `UMBOD_CONFIG_DIR` must NOT resolve to a bare
        // relative path (which would silently write the registry into the
        // current directory and mis-root every later `--project` lookup);
        // it must behave like "unset" and fall through to XDG.
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
        std::env::set_var("UMBOD_CONFIG_DIR", "");
        std::env::set_var("XDG_CONFIG_HOME", "/xdg/dir");
        std::env::set_var("HOME", "/home/dir");

        assert_eq!(config_dir().unwrap(), PathBuf::from("/xdg/dir/umbod"));
    }

    #[test]
    fn config_dir_treats_empty_xdg_as_unset_and_falls_through_to_home() {
        // Same hazard on the XDG tier: an empty `XDG_CONFIG_HOME` must not
        // yield the bare relative path `umbod`, but fall through to HOME.
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
        std::env::remove_var("UMBOD_CONFIG_DIR");
        std::env::set_var("XDG_CONFIG_HOME", "");
        std::env::set_var("HOME", "/home/dir");

        assert_eq!(config_dir().unwrap(), PathBuf::from("/home/dir/.config/umbod"));
    }

    // --- ProjectEntry::resolved_path -----------------------------------

    #[test]
    fn resolved_path_absolute_passes_through_unchanged() {
        let entry = ProjectEntry {
            path: PathBuf::from("/abs/somewhere"),
        };
        assert_eq!(entry.resolved_path().unwrap(), PathBuf::from("/abs/somewhere"));
    }

    #[test]
    fn resolved_path_relative_joins_onto_config_dir() {
        let _lock = ENV_GUARD.lock().unwrap();
        let _scope = EnvVarScope::new(&CONFIG_ENV_VARS);
        std::env::set_var("UMBOD_CONFIG_DIR", "/override/dir");

        let entry = ProjectEntry {
            path: PathBuf::from("relative/project"),
        };
        assert_eq!(
            entry.resolved_path().unwrap(),
            PathBuf::from("/override/dir/relative/project")
        );
    }

    // --- CRUD --------------------------------------------------------

    mod crud {
        use super::*;

        /// Create a fresh tempdir that passes both tiers of
        /// `ProjectRegistry::add`/`::reassign`'s path validation: it
        /// exists as a real directory, and it looks like an umbod
        /// project (a `__threads__/` subdirectory) per
        /// `crate::topics::is_umbod_project`. Every CRUD test below
        /// that calls `add`/`reassign` on a path meant to succeed needs
        /// one of these instead of a fictional string like `/abs/alpha`.
        fn project_dir() -> tempfile::TempDir {
            let dir = tempfile::tempdir().expect("tempdir");
            std::fs::create_dir_all(dir.path().join(crate::topics::THREADS_DIR))
                .expect("mkdir __threads__");
            dir
        }

        #[test]
        fn add_then_get_round_trips_the_entry() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry
                .add("alpha", dir.path().to_path_buf())
                .expect("add");
            let entry = registry.get("alpha").expect("just-added entry must be present");
            assert_eq!(entry.path, dir.path());
        }

        #[test]
        fn add_rejects_duplicate_name() {
            let mut registry = ProjectRegistry::default();
            let first = project_dir();
            let other = project_dir();
            registry.add("alpha", first.path().to_path_buf()).expect("first add");
            let err = registry
                .add("alpha", other.path().to_path_buf())
                .expect_err("duplicate add must error");
            assert!(
                err.to_string().contains("already exists"),
                "unexpected message: {err}"
            );
            // The original entry must be untouched by the rejected add.
            assert_eq!(registry.get("alpha").unwrap().path, first.path());
        }

        #[test]
        fn add_rejects_name_failing_slug_validation() {
            // `validate_slug` runs before any path validation, so the
            // bogus `/abs/x` path here never actually gets checked —
            // this test exercises name validation only.
            let mut registry = ProjectRegistry::default();
            let err = registry
                .add("Not-A-Slug", PathBuf::from("/abs/x"))
                .expect_err("uppercase name must fail validate_slug");
            assert!(err.to_string().contains("invalid topic slug"), "unexpected message: {err}");
        }

        #[test]
        fn add_rejects_path_that_does_not_exist() {
            let mut registry = ProjectRegistry::default();
            let parent = tempfile::tempdir().expect("tempdir");
            let missing = parent.path().join("does-not-exist-here");
            let err = registry
                .add("alpha", missing)
                .expect_err("nonexistent path must error");
            assert!(
                matches!(err.downcast_ref::<UmbodError>(), Some(UmbodError::NotFound(_))),
                "expected UmbodError::NotFound, got: {err}"
            );
        }

        #[test]
        fn add_rejects_real_directory_without_threads_dir() {
            let mut registry = ProjectRegistry::default();
            let bare = tempfile::tempdir().expect("tempdir");
            let err = registry
                .add("alpha", bare.path().to_path_buf())
                .expect_err("a directory with no __threads__/ must error");
            assert!(
                matches!(err.downcast_ref::<UmbodError>(), Some(UmbodError::InvalidArgument(_))),
                "expected UmbodError::InvalidArgument, got: {err}"
            );
        }

        #[test]
        fn remove_deletes_the_entry() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry.add("alpha", dir.path().to_path_buf()).expect("add");
            registry.remove("alpha").expect("remove");
            assert!(registry.get("alpha").is_none());
        }

        #[test]
        fn remove_rejects_missing_name_and_lists_known_names() {
            let mut registry = ProjectRegistry::default();
            let alpha = project_dir();
            let beta = project_dir();
            registry.add("alpha", alpha.path().to_path_buf()).expect("add");
            registry.add("beta", beta.path().to_path_buf()).expect("add");
            let err = registry.remove("gamma").expect_err("missing name must error");
            let msg = err.to_string();
            assert!(msg.contains("alpha") && msg.contains("beta"), "unexpected message: {msg}");
        }

        #[test]
        fn rename_preserves_path() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry.add("alpha", dir.path().to_path_buf()).expect("add");
            registry.rename("alpha", "alpha-renamed").expect("rename");
            assert!(registry.get("alpha").is_none(), "old name must be gone");
            assert_eq!(
                registry.get("alpha-renamed").expect("new name must be present").path,
                dir.path(),
                "rename must preserve the path unchanged"
            );
        }

        #[test]
        fn rename_rejects_missing_old_name_and_lists_known_names() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry.add("alpha", dir.path().to_path_buf()).expect("add");
            let err = registry
                .rename("does-not-exist", "whatever")
                .expect_err("missing old name must error");
            assert!(err.to_string().contains("alpha"), "unexpected message: {err}");
        }

        #[test]
        fn rename_rejects_invalid_new_slug() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry.add("alpha", dir.path().to_path_buf()).expect("add");
            let err = registry
                .rename("alpha", "Not Valid")
                .expect_err("invalid new slug must error");
            assert!(err.to_string().contains("invalid topic slug"), "unexpected message: {err}");
            // The original entry must survive the rejected rename.
            assert!(registry.get("alpha").is_some());
        }

        #[test]
        fn reassign_changes_only_the_path() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            let moved = project_dir();
            registry.add("alpha", dir.path().to_path_buf()).expect("add");
            registry
                .reassign("alpha", moved.path().to_path_buf())
                .expect("reassign");
            assert_eq!(
                registry.get("alpha").expect("name unchanged").path,
                moved.path()
            );
            assert_eq!(registry.list().count(), 1, "reassign must not add or remove entries");
        }

        #[test]
        fn reassign_rejects_missing_name_and_lists_known_names() {
            // `require_known` runs before any path validation in
            // `reassign`, so the bogus `/abs/gamma` path here never
            // actually gets checked — this test exercises name lookup
            // only.
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry.add("alpha", dir.path().to_path_buf()).expect("add");
            let err = registry
                .reassign("gamma", PathBuf::from("/abs/gamma"))
                .expect_err("missing name must error");
            assert!(err.to_string().contains("alpha"), "unexpected message: {err}");
        }

        #[test]
        fn reassign_rejects_path_that_does_not_exist() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry.add("alpha", dir.path().to_path_buf()).expect("add");
            let parent = tempfile::tempdir().expect("tempdir");
            let missing = parent.path().join("does-not-exist-here");
            let err = registry
                .reassign("alpha", missing)
                .expect_err("nonexistent path must error");
            assert!(
                matches!(err.downcast_ref::<UmbodError>(), Some(UmbodError::NotFound(_))),
                "expected UmbodError::NotFound, got: {err}"
            );
        }

        #[test]
        fn reassign_rejects_real_directory_without_threads_dir() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry.add("alpha", dir.path().to_path_buf()).expect("add");
            let bare = tempfile::tempdir().expect("tempdir");
            let err = registry
                .reassign("alpha", bare.path().to_path_buf())
                .expect_err("a directory with no __threads__/ must error");
            assert!(
                matches!(err.downcast_ref::<UmbodError>(), Some(UmbodError::InvalidArgument(_))),
                "expected UmbodError::InvalidArgument, got: {err}"
            );
        }

        #[test]
        fn relative_path_is_absolutized_against_cwd_without_canonicalizing() {
            // `require_existing_dir` (now wired into `add`) needs a path
            // that really exists, so — unlike the pre-validation version
            // of this test — this creates one relative to the actual
            // process cwd (`tempfile::tempdir()` always resolves its
            // base to an absolute path internally, so it cannot produce
            // a relative `TempDir::path()`) and tears it down afterward
            // even on an early panic.
            struct Cleanup(PathBuf);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }

            let cwd = std::env::current_dir().expect("cwd");
            let unique = format!(
                ".umbod-test-relpath-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .expect("system time")
                    .as_nanos()
            );
            let relative = PathBuf::from(&unique);
            let absolute = cwd.join(&relative);
            std::fs::create_dir_all(absolute.join(crate::topics::THREADS_DIR))
                .expect("mkdir __threads__");
            let _cleanup = Cleanup(absolute);

            let mut registry = ProjectRegistry::default();
            registry
                .add("alpha", relative.clone())
                .expect("add with relative path");
            assert_eq!(
                registry.get("alpha").unwrap().path,
                cwd.join(&relative),
                "relative path must be joined onto cwd, not canonicalized"
            );
        }

        #[test]
        fn absolute_path_passes_through_unchanged() {
            let mut registry = ProjectRegistry::default();
            let dir = project_dir();
            registry
                .add("alpha", dir.path().to_path_buf())
                .expect("add with absolute path");
            assert_eq!(registry.get("alpha").unwrap().path, dir.path());
        }

        #[test]
        fn list_enumerates_in_sorted_name_order() {
            let mut registry = ProjectRegistry::default();
            let zebra = project_dir();
            let alpha = project_dir();
            let mango = project_dir();
            registry.add("zebra", zebra.path().to_path_buf()).expect("add");
            registry.add("alpha", alpha.path().to_path_buf()).expect("add");
            registry.add("mango", mango.path().to_path_buf()).expect("add");
            let names: Vec<&str> = registry.list().map(|(name, _)| name).collect();
            assert_eq!(names, vec!["alpha", "mango", "zebra"]);
        }
    }
}
