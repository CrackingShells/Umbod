//! Terminal-aware ANSI styling for `wkas` read commands.
//!
//! Resolution order for "should I emit colour escapes?":
//!
//! 1. The caller-supplied `--no-color` flag from the global CLI surface
//!    wins (explicit user intent always trumps detection).
//! 2. The `NO_COLOR` environment variable disables when set to a
//!    non-empty value (<https://no-color.org/>).
//! 3. If stdout is not connected to a terminal (pipe, redirect, captured
//!    by tests via writer-aware entry points), styling is disabled.
//! 4. Otherwise, styling is enabled.
//!
//! The module also parses `LS_COLORS` so future renderers can colour
//! filesystem paths with the user's existing palette. The current
//! consumers (`status`, `show`, `asks`, `next`, `log`, `validate`,
//! `questions`) only need the [`paint_state`] entry point; [`paint_path`]
//! is wired in for the upcoming `wkas log` / `wkas search-reports`
//! polish work.
//!
//! ## Relationship to [`crate::commands::pi::style`]
//!
//! `commands::pi::style` is the per-tier styler used by the dashboard
//! row renderer. It still works and is still called from
//! [`crate::commands::pi::status::run_status_to`]. The new
//! [`ColorConfig`] is the cross-cutting *configuration* object: it
//! decides whether colour is on, parses `LS_COLORS`, and feeds the
//! per-tier paint helpers in this module. The two layers are
//! complementary — `style::Styler` paints, `ColorConfig` decides.

use std::collections::HashMap;
use std::env;
use std::io::IsTerminal as _;
use std::path::Path;

use crate::state::TopicState;

/// Configuration produced by [`detect`] and consumed by [`paint_state`]
/// and [`paint_path`].
///
/// Cheap to clone (a `bool` plus an optional `HashMap`). Constructed
/// once per command invocation and threaded through the renderer.
#[derive(Debug, Clone)]
pub struct ColorConfig {
    /// `true` iff styling escapes should be emitted.
    enabled: bool,
    /// Parsed `LS_COLORS` palette (key → SGR parameters), when present.
    /// `None` when the environment variable is unset or empty.
    ls_colors: Option<HashMap<String, String>>,
}

impl ColorConfig {
    /// `true` when ANSI escapes should be emitted.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// Borrow the parsed `LS_COLORS` palette, if any.
    #[must_use]
    pub const fn ls_colors(&self) -> Option<&HashMap<String, String>> {
        self.ls_colors.as_ref()
    }

    /// Build a config with styling forced off.
    ///
    /// Used by tests and by the JSON code path (where colour bytes
    /// would corrupt the machine-readable output).
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            ls_colors: None,
        }
    }
}

/// Detect whether ANSI escapes should be emitted.
///
/// `global_no_color` is the value of the global `--no-color` flag from
/// the top-level [`crate::cli::Cli`]. The function is environment-aware
/// — see the module docstring for the four-step resolution order.
///
/// # Errors
///
/// Infallible. Returns a config with `enabled = false` whenever any
/// signal demands no colour; never returns an error.
#[must_use]
pub fn detect(global_no_color: bool) -> ColorConfig {
    let env_disables = env::var("NO_COLOR").is_ok_and(|v| !v.is_empty());
    // BORROW: `std::io::stdout()` returns an owned handle; we only
    // probe it for terminal-ness and immediately drop.
    let stdout_is_tty = std::io::stdout().is_terminal();
    let enabled = !global_no_color && !env_disables && stdout_is_tty;
    let ls_colors = parse_ls_colors_env();
    ColorConfig { enabled, ls_colors }
}

/// Detect a config but ignore the isatty probe — used by writer-aware
/// entry points that capture output into a `Vec<u8>` (where stdout is
/// not the writer of record).
///
/// `force_enabled = true` lets tests opt into ANSI emission even though
/// the test harness pipes stdout, so the assertion can pin down the
/// exact escape sequence the renderer would emit on a real terminal.
///
/// # Errors
///
/// Infallible. See [`detect`] for the precedence rules; this variant
/// simply replaces the isatty probe with `force_enabled`.
#[must_use]
pub fn detect_for_writer(global_no_color: bool, force_enabled: bool) -> ColorConfig {
    let env_disables = env::var("NO_COLOR").is_ok_and(|v| !v.is_empty());
    let enabled = !global_no_color && !env_disables && force_enabled;
    let ls_colors = parse_ls_colors_env();
    ColorConfig { enabled, ls_colors }
}

/// Parse the `LS_COLORS` environment variable into a key → SGR map.
///
/// Returns `None` when the variable is unset or empty. The parser is
/// intentionally tolerant: malformed entries (no `=`) are skipped, and
/// blank keys / values are dropped. The full BSD/GNU LS_COLORS grammar
/// is not modelled — only the `key=sgr` shape that covers >99% of real
/// palettes.
fn parse_ls_colors_env() -> Option<HashMap<String, String>> {
    let raw = env::var("LS_COLORS").ok()?;
    if raw.is_empty() {
        return None;
    }
    Some(parse_ls_colors_str(&raw))
}

/// Parse the supplied `LS_COLORS`-style string into a key → SGR map.
///
/// Public so the integration test in `tests/ux_color.rs` can cover the
/// parser without the indirection of the environment variable.
///
/// # Errors
///
/// Infallible. Malformed entries (no `=`, empty key, empty value) are
/// silently skipped.
#[must_use]
pub fn parse_ls_colors_str(raw: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for entry in raw.split(':') {
        if entry.is_empty() {
            continue;
        }
        if let Some((k, v)) = entry.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                // BORROW: `to_owned()` is required because the parsed
                // map outlives the `&str` slice we are iterating.
                out.insert(key.to_owned(), val.to_owned());
            }
        }
    }
    out
}

/// Paint a [`TopicState`] label with the design plan's per-state palette.
///
/// State → colour mapping (R01 §"PI dashboard sweep"):
///
/// | State           | Colour        |
/// |-----------------|---------------|
/// | `Active`        | green   (32)  |
/// | `NeedsPiReview` | yellow  (33)  |
/// | `PiReviewed`    | cyan    (36)  |
/// | `Blocked`       | red     (31)  |
/// | `Stalled`       | red     (31)  |
/// | `Paused`        | grey    (90)  |
/// | `Closed`        | grey    (90)  |
///
/// Returns the bare textual form when [`ColorConfig::enabled`] is
/// `false`, matching `wkas status --no-color`.
#[must_use]
pub fn paint_state(s: TopicState, cfg: &ColorConfig) -> String {
    let label = state_label(s);
    if !cfg.enabled {
        return label.to_owned();
    }
    let code = state_sgr(s);
    format!("\x1b[{code}m{label}\x1b[0m")
}

/// Lower-case kebab label for `state`, mirroring [`TopicState`]'s
/// [`std::fmt::Display`] impl. Re-implemented as a `const fn` here so
/// the [`paint_state`] hot path avoids the formatter round-trip.
const fn state_label(state: TopicState) -> &'static str {
    match state {
        TopicState::Active => "active",
        TopicState::NeedsPiReview => "needs-pi-review",
        TopicState::PiReviewed => "pi-reviewed",
        TopicState::Blocked => "blocked",
        TopicState::Paused => "paused",
        TopicState::Stalled => "stalled",
        TopicState::Closed => "closed",
    }
}

/// SGR parameter for `state`'s pigment.
const fn state_sgr(state: TopicState) -> &'static str {
    match state {
        TopicState::Active => "32",
        TopicState::NeedsPiReview => "33",
        TopicState::PiReviewed => "36",
        TopicState::Blocked | TopicState::Stalled => "31",
        TopicState::Paused | TopicState::Closed => "90",
    }
}

/// Paint a filesystem path using the user's `LS_COLORS` palette when
/// available; otherwise emit a default cyan envelope (or plain text
/// when [`ColorConfig::enabled`] is `false`).
///
/// Lookup precedence inside `LS_COLORS`:
/// 1. Exact-extension match (`*.<ext>` key).
/// 2. Filesystem-type fallback (`di` for directories, `fi` for files).
///
/// Files that fail both lookups fall back to the default cyan rendering.
#[must_use]
pub fn paint_path(p: &Path, cfg: &ColorConfig) -> String {
    let display = p.display().to_string();
    if !cfg.enabled {
        return display;
    }
    let code = lookup_path_sgr(p, cfg).unwrap_or_else(|| "36".to_owned());
    format!("\x1b[{code}m{display}\x1b[0m")
}

/// Internal: find the SGR string for `p` in `cfg.ls_colors`. Returns
/// `None` when no entry matches.
fn lookup_path_sgr(p: &Path, cfg: &ColorConfig) -> Option<String> {
    let palette = cfg.ls_colors.as_ref()?;
    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
        let key = format!("*.{ext}");
        if let Some(v) = palette.get(&key) {
            // BORROW: clone the palette value because the caller wants
            // an owned `String` it can splice into a `format!`.
            return Some(v.clone());
        }
    }
    let key = if p.is_dir() { "di" } else { "fi" };
    palette.get(key).cloned()
}
