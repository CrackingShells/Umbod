//! Minimal terminal-aware ANSI styling helper for PI read commands.
//!
//! Keeps the styling surface intentionally tiny: a single
//! [`Styler`] type that emits ANSI escapes when colors are
//! enabled and bare text otherwise. The richer renderer lives in
//! the future `cmd_ux_polish` leaf; this module ships only what
//! `wkas status` / `show` / `asks` / `next` need to surface
//! state-tier semantic colors.
//!
//! Color resolution order for "should I emit escapes?":
//! 1. Caller-supplied `no_color` flag from the global CLI surface
//!    wins (explicit user intent).
//! 2. Otherwise, honour the `NO_COLOR` environment variable
//!    (<https://no-color.org/>) — any non-empty value disables.
//! 3. Otherwise, default to enabled. We do not probe `isatty` on
//!    purpose: tests pipe stdout through `assert!(out.contains(...))`
//!    and need stable, deterministic shape; the harder isatty
//!    detection lives in the polish leaf.
//!
//! Symbol vocabulary (matches the leaf spec):
//! - `OK`  → `✓`
//! - `BAD` → `✗`
//! - `WARN` → `⚠`
//! - `ARROW` → `→`
//! - `PAUSE` → `⏸`
//! - `LOCK` → `🔒`

use std::env;

/// Semantic color tiers used by the PI-read renderers.
///
/// Each tier maps to one ANSI SGR escape; the polish leaf may add
/// brightness / underline modifiers but the tier names stay stable.
// EXHAUSTIVE: the tier set is the public color contract surfaced by
// `wkas status` / `show` / `asks` / `next`. Adding a tier means a new
// state-tier mapping in the design plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Active topics / fresh signals — green.
    Active,
    /// Needs-pi-review / near-stall — yellow.
    Warn,
    /// Blocked / stalled / escalated — red.
    Bad,
    /// Paused / closed — grey.
    Muted,
    /// No styling (plain text). Pending deletion of this whole module.
    #[allow(dead_code)]
    Plain,
}

/// Tiny helper that knows how to wrap a string with the right ANSI
/// escapes — or pass it through unchanged when colors are off.
#[derive(Debug, Clone, Copy)]
pub struct Styler {
    /// `true` iff styling is enabled at construction.
    enabled: bool,
}

impl Styler {
    /// Build a [`Styler`] honouring the global `--no-color` flag and
    /// the `NO_COLOR` environment variable.
    #[must_use]
    pub fn new(no_color: bool) -> Self {
        let env_disables = env::var("NO_COLOR").is_ok_and(|v| !v.is_empty());
        Self {
            enabled: !(no_color || env_disables),
        }
    }

    /// Wrap `text` with the SGR escapes for `tier`. Returns the
    /// borrowed `text` unchanged when styling is disabled or when
    /// `tier == Tier::Plain`.
    #[must_use]
    pub fn paint(&self, tier: Tier, text: &str) -> String {
        if !self.enabled || matches!(tier, Tier::Plain) {
            return text.to_owned();
        }
        let code = match tier {
            Tier::Active => "32", // green
            Tier::Warn => "33",   // yellow
            Tier::Bad => "31",    // red
            Tier::Muted => "90",  // bright black / grey
            Tier::Plain => "0",
        };
        format!("\x1b[{code}m{text}\x1b[0m")
    }
}
