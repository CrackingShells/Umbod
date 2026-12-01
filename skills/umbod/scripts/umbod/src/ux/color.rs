//! Terminal-aware ANSI styling for `umbod` read commands.
//!
//! This is the single colour-decision authority for the entire `umbod`
//! binary. All tier-based painting for renderers should use
//! [`ColorConfig::paint_tier`]; state-specific painting uses
//! [`paint_state`]; path painting uses [`paint_path`].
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
//! [`detect`] is the single decision entry point; call it once at
//! dispatch time and thread the resulting [`ColorConfig`] everywhere.
//!
//! The module also parses `LS_COLORS` so future renderers can colour
//! filesystem paths with the user's existing palette. The current
//! consumers (`status`, `show`, `asks`, `next`, `log`, `validate`,
//! `questions`) only need the [`paint_state`] entry point; [`paint_path`]
//! is wired in for the upcoming `umbod log` / `umbod search-reports`
//! polish work.
//!
//! ## Single colour authority
//!
//! This module is the cross-cutting *authority*: it decides whether colour
//! is on, parses `LS_COLORS`, and exposes [`ColorConfig::paint_tier`] with
//! the canon SGR codes (`active=green32, warn=yellow33, bad=red31,
//! muted=grey90`). All commands use [`ColorConfig::paint_tier`] or the
//! semantic helpers below; no raw ANSI escape bytes elsewhere in `src/`.

use std::collections::HashMap;
use std::env;
use std::io::IsTerminal as _;
use std::path::Path;

use crate::state::TopicState;
use crate::ux::render::doc::Field;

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

    /// Build a config with styling forced on and no `LS_COLORS` palette.
    ///
    /// The deterministic counterpart of [`detect_for_writer`]`(false, true)`
    /// for tests and fixtures: it never reads the environment, so output
    /// does not depend on the ambient `LS_COLORS` of whoever runs the
    /// suite ([`paint_path`] falls back to its canonical colour).
    #[must_use]
    pub const fn forced() -> Self {
        Self {
            enabled: true,
            ls_colors: None,
        }
    }

    /// Paint `text` with the canon SGR colour for `tier`.
    ///
    /// Returns `text` unchanged when `self.enabled` is `false` or
    /// when `tier` is [`Tier::Plain`].
    ///
    /// SGR code → tier mapping (canon colour roles):
    ///
    /// | Tier    | SGR | Colour              |
    /// |---------|-----|---------------------|
    /// | Active  | 32  | green               |
    /// | Warn    | 33  | yellow              |
    /// | Bad     | 31  | red                 |
    /// | Muted   | 90  | bright-black / grey |
    /// | Plain   | —   | (no wrapping)       |
    #[must_use]
    pub fn paint_tier(&self, tier: Tier, text: &str) -> String {
        if !self.enabled || matches!(tier, Tier::Plain) {
            // BORROW: `to_owned()` converts the `&str` to an owned
            // `String` so the return type is uniform across branches.
            return text.to_owned();
        }
        let code = match tier {
            Tier::Active => "32", // green
            Tier::Warn => "33",   // yellow
            Tier::Bad => "31",    // red
            Tier::Muted => "90",  // bright-black / grey
            Tier::Plain => "0",   // unreachable; handled above
        };
        format!("\x1b[{code}m{text}\x1b[0m")
    }
}

/// Semantic colour tier used by [`ColorConfig::paint_tier`].
///
/// The per-tier SGR codes are the canon colour roles from the output canon
/// (`active=green32, warn=yellow33, bad=red31, muted=grey90`).
// EXHAUSTIVE: tier names are the public colour contract for all renderers;
// adding a tier is a deliberate canon change, not a silent extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Active topics / fresh signals — green (SGR 32).
    Active,
    /// Needs-pi-review / near-stall — yellow (SGR 33).
    Warn,
    /// Blocked / stalled / escalated — red (SGR 31).
    Bad,
    /// Paused / closed — bright-black / grey (SGR 90).
    Muted,
    /// No styling; text passes through unchanged.
    Plain,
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

/// Detect whether ANSI escapes should be emitted when writing to **stderr**.
///
/// Mirrors [`detect`] exactly but probes `stderr` instead of `stdout`.
/// Use this for error output so the colour decision matches the actual
/// writer when stdout is a pipe and stderr is still a TTY (or vice-versa).
///
/// Resolution order is identical to [`detect`]:
/// 1. `global_no_color` (`--no-color` CLI flag) — explicit user intent wins.
/// 2. `NO_COLOR` environment variable — non-empty value disables.
/// 3. `std::io::stderr().is_terminal()` — true iff stderr is a real TTY.
/// 4. Otherwise, styling is enabled.
///
/// # Errors
///
/// Infallible. Returns a config with `enabled = false` whenever any signal
/// demands no colour.
#[must_use]
pub fn detect_stderr(global_no_color: bool) -> ColorConfig {
    let env_disables = env::var("NO_COLOR").is_ok_and(|v| !v.is_empty());
    // BORROW: `std::io::stderr()` returns an owned handle; we only
    // probe it for terminal-ness and immediately drop.
    let stderr_is_tty = std::io::stderr().is_terminal();
    let enabled = !global_no_color && !env_disables && stderr_is_tty;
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
/// `false`, matching `umbod status --no-color`.
#[must_use]
pub fn paint_state(s: TopicState, cfg: &ColorConfig) -> String {
    paint_in_state(s, state_label(s), cfg)
}

/// Paint arbitrary `text` in `s`'s state colour ([`state_sgr`]): the one
/// place a state SGR is wrapped around text, shared by [`paint_state`]
/// (the state's own label) and [`paint_field`]'s `StatedId` arm (a
/// project name). Bare `text` when [`ColorConfig::enabled`] is `false`.
fn paint_in_state(s: TopicState, text: &str, cfg: &ColorConfig) -> String {
    if !cfg.enabled {
        // BORROW: owned `String` so both branches return the same type.
        return text.to_owned();
    }
    let code = state_sgr(s);
    format!("\x1b[{code}m{text}\x1b[0m")
}

/// Strip SGR sequences (`ESC [ ... m`) so tests can compare column
/// offsets on the visible text. Lives beside the painters that emit them.
#[cfg(test)]
pub(crate) fn strip_sgr(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for t in chars.by_ref() {
                if t == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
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

/// Paint `text` with the `t.h1` emphasis: bold + accent blue (SGR `1;34`).
///
/// Returns `text` unchanged when [`ColorConfig::enabled`] is `false`.
#[must_use]
pub fn paint_h1(text: &str, cfg: &ColorConfig) -> String {
    if !cfg.enabled {
        // BORROW: return an owned `String` so the return type is uniform.
        return text.to_owned();
    }
    format!("\x1b[1;34m{text}\x1b[0m")
}

/// Paint `text` with the `t.h2` emphasis: bold (SGR `1`).
///
/// Returns `text` unchanged when [`ColorConfig::enabled`] is `false`.
#[must_use]
pub fn paint_h2(text: &str, cfg: &ColorConfig) -> String {
    if !cfg.enabled {
        // BORROW: return an owned `String` so the return type is uniform.
        return text.to_owned();
    }
    format!("\x1b[1m{text}\x1b[0m")
}

/// Paint `text` with the `t.label` / `c.label` emphasis: dim (SGR `2`).
///
/// Returns `text` unchanged when [`ColorConfig::enabled`] is `false`.
#[must_use]
pub fn paint_label(text: &str, cfg: &ColorConfig) -> String {
    if !cfg.enabled {
        // BORROW: return an owned `String` so the return type is uniform.
        return text.to_owned();
    }
    format!("\x1b[2m{text}\x1b[0m")
}

/// Paint `text` with the `t.muted` emphasis: dim + grey (SGR `2;90`).
///
/// Returns `text` unchanged when [`ColorConfig::enabled`] is `false`.
#[must_use]
pub fn paint_muted(text: &str, cfg: &ColorConfig) -> String {
    if !cfg.enabled {
        // BORROW: return an owned `String` so the return type is uniform.
        return text.to_owned();
    }
    format!("\x1b[2;90m{text}\x1b[0m")
}

/// Paint `glyph` in the colour associated with `accent`'s semantic type.
///
/// This is the single entry point for gutter-bar painting in renderers.
/// Rooting all accent colouring here keeps every SGR emission inside
/// `ux::color` and prevents renderers from constructing raw escape
/// literals.
///
/// ## Accent variant mapping
///
/// | `Field` variant               | SGR applied                                  |
/// |-------------------------------|----------------------------------------------|
/// | `Field::State(s)`             | per-state colour (see [`paint_state`])       |
/// | `Field::Severity { sev, … }`  | tier colour for `sev` (Ok→32, Warn→33, …)   |
/// | All other variants            | no wrapping — bare `glyph` returned          |
///
/// Returns bare `glyph` when [`ColorConfig::enabled`] is `false`,
/// preserving plain-text layout (the gutter column is still visible).
#[must_use]
pub fn paint_accent_glyph(accent: &Field, glyph: &str, cfg: &ColorConfig) -> String {
    use crate::ux::render::doc::Severity;
    if !cfg.enabled {
        // BORROW: return an owned `String` so the return type is uniform.
        return glyph.to_owned();
    }
    match accent {
        Field::State(s) => {
            let code = state_sgr(*s);
            format!("\x1b[{code}m{glyph}\x1b[0m")
        }
        Field::Severity { severity, .. } => {
            let tier = match severity {
                Severity::Ok => Tier::Active,
                Severity::Warn => Tier::Warn,
                Severity::Bad => Tier::Bad,
                Severity::Info => Tier::Plain,
            };
            cfg.paint_tier(tier, glyph)
        }
        // EXPLICIT: other accent variants (Id, Plain, Outcome, …) carry
        // no canonical colour role for the gutter; return plain glyph.
        _ => glyph.to_owned(),
    }
}

/// Plain label for a [`crate::state::Priority`].
#[must_use]
pub(crate) const fn priority_label(p: crate::state::Priority) -> &'static str {
    match p {
        crate::state::Priority::High => "high",
        crate::state::Priority::Normal => "normal",
        crate::state::Priority::Low => "low",
    }
}

/// Paint a [`Field`] value as a styled string.
///
/// The ONE `Field` painter: [`crate::ux::render::human::HumanRenderer`]
/// delegates here, and one-line success summaries use it directly, so
/// every surface shares the same colour roles:
///
/// | [`Field`] variant        | Rendered as                                    |
/// |--------------------------|------------------------------------------------|
/// | `State(s)`               | per-state colour via [`paint_state`]           |
/// | `Priority(p)`            | muted label via [`paint_muted`]                |
/// | `StatedId { text, st }`  | `st`'s state colour, or muted when `None`      |
/// | `Count(n)`, `Id(s)`, …   | plain string (no colour wrapping)              |
/// | `Severity { text, sev }` | tier colour matching `sev`                     |
///
/// Returns plain text when [`ColorConfig::enabled`] is `false`.
#[must_use]
pub fn paint_field(field: &Field, cfg: &ColorConfig) -> String {
    use crate::ux::render::doc::Severity;
    match field {
        Field::State(s) => paint_state(*s, cfg),
        Field::Priority(p) => paint_muted(priority_label(*p), cfg),
        Field::Count(n) => n.to_string(),
        Field::Id(s) => paint_muted(s, cfg),
        // The ONE `StatedId` painting arm: the state's own SGR, or muted
        // when there is no state.
        Field::StatedId { text, state } => match state {
            Some(s) => paint_in_state(*s, text, cfg),
            None => paint_muted(text, cfg),
        },
        Field::Path(p) => paint_path(p, cfg),
        Field::Outcome(s) | Field::Plain(s) => s.clone(),
        Field::Severity { text, severity } => {
            let tier = match severity {
                Severity::Ok => Tier::Active,
                Severity::Warn => Tier::Warn,
                Severity::Bad => Tier::Bad,
                Severity::Info => Tier::Plain,
            };
            cfg.paint_tier(tier, text)
        }
    }
}

// ===========================================================================
// Unit tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ux::render::doc::Field;

    /// Verify that `paint_accent_glyph` wraps the glyph in the correct
    /// state SGR when colour is enabled, and returns the bare glyph when
    /// colour is disabled (no escape bytes emitted).
    #[test]
    fn paint_accent_glyph_state_enabled_wraps_in_state_sgr() {
        let cfg = ColorConfig {
            enabled: true,
            ls_colors: None,
        };
        let result = paint_accent_glyph(&Field::State(TopicState::Active), "▏", &cfg);
        assert_eq!(result, "\x1b[32m▏\x1b[0m");
    }

    #[test]
    fn paint_accent_glyph_disabled_returns_bare_glyph() {
        let cfg = ColorConfig::disabled();
        let result = paint_accent_glyph(&Field::State(TopicState::Active), "▏", &cfg);
        assert_eq!(result, "▏");
    }

    /// Verify that `paint_tier(Tier::Active, "active")` wraps in the
    /// canonical green SGR sequence when colour is enabled, and returns
    /// the bare text when disabled.
    #[test]
    fn paint_tier_active_enabled_wraps_green() {
        let cfg = ColorConfig {
            enabled: true,
            ls_colors: None,
        };
        let result = cfg.paint_tier(Tier::Active, "active");
        assert_eq!(result, "\x1b[32mactive\x1b[0m");
    }

    #[test]
    fn paint_tier_disabled_returns_plain() {
        let cfg = ColorConfig::disabled();
        let result = cfg.paint_tier(Tier::Active, "active");
        assert_eq!(result, "active");
    }

    #[test]
    fn paint_tier_plain_never_wraps() {
        let cfg = ColorConfig {
            enabled: true,
            ls_colors: None,
        };
        let result = cfg.paint_tier(Tier::Plain, "plain text");
        assert_eq!(result, "plain text");
    }

    #[test]
    fn paint_tier_warn_wraps_yellow() {
        let cfg = ColorConfig {
            enabled: true,
            ls_colors: None,
        };
        assert_eq!(cfg.paint_tier(Tier::Warn, "warn"), "\x1b[33mwarn\x1b[0m");
    }

    #[test]
    fn paint_tier_bad_wraps_red() {
        let cfg = ColorConfig {
            enabled: true,
            ls_colors: None,
        };
        assert_eq!(cfg.paint_tier(Tier::Bad, "bad"), "\x1b[31mbad\x1b[0m");
    }

    #[test]
    fn paint_tier_muted_wraps_grey() {
        let cfg = ColorConfig {
            enabled: true,
            ls_colors: None,
        };
        assert_eq!(cfg.paint_tier(Tier::Muted, "muted"), "\x1b[90mmuted\x1b[0m");
    }

    /// `detect_stderr` with `force_enabled` path verified via
    /// `detect_for_writer` (same logic, writer-agnostic). When
    /// `global_no_color = false` and no `NO_COLOR` env and `force_enabled
    /// = true`, styling is on.
    #[test]
    fn detect_stderr_enabled_wraps_in_colour() {
        // Use detect_for_writer as a proxy: it shares the same
        // `!global_no_color && !env_disables && force_enabled` logic;
        // the only difference is which fd is probed, which the test
        // harness cannot guarantee.
        let cfg = detect_for_writer(false, true);
        assert!(
            cfg.enabled(),
            "detect_stderr equivalent: forced-on must yield enabled=true"
        );
        // Verify colour actually wraps text.
        let wrapped = cfg.paint_tier(Tier::Bad, "err");
        assert_eq!(wrapped, "\x1b[31merr\x1b[0m");
    }

    /// `detect_stderr` disabled path: `--no-color` (`global_no_color =
    /// true`) forces styling off regardless of the terminal probe.
    #[test]
    fn detect_stderr_disabled_returns_bare() {
        // Use detect_for_writer with force_enabled=true so the isatty
        // result would otherwise be on — proving the flag wins.
        let cfg = detect_for_writer(true, true);
        assert!(
            !cfg.enabled(),
            "detect_stderr equivalent: --no-color must yield enabled=false"
        );
        let text = cfg.paint_tier(Tier::Bad, "err");
        assert_eq!(text, "err", "disabled config must return bare text");
        assert!(
            !text.contains('\x1b'),
            "disabled config must emit no escape bytes"
        );
    }
}
