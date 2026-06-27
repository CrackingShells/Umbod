//! Integration tests for [`umbod::ux::color`] — Step 1 of the
//! `cmd_ux_polish` leaf.
//!
//! Covers:
//! - `--no-color` flag forces styling off.
//! - `NO_COLOR` env var (when set non-empty) forces styling off.
//! - Writer-aware detection (no isatty probe) leaves the caller in
//!   charge — [`detect_for_writer`] respects the explicit
//!   `force_enabled` knob.
//! - `LS_COLORS` parsing covers the `key=sgr` shape and tolerates
//!   malformed entries.
//! - `paint_state` returns the bare label when disabled and an
//!   ANSI-wrapped string when enabled.
//!
//! The tests deliberately avoid touching real environment variables
//! across test boundaries by serialising the env-mutating tests behind
//! a coarse `Mutex` (Rust's `std::env::set_var` is process-global).

use std::sync::Mutex;

use umbod::state::TopicState;
use umbod::ux::color::{detect, detect_for_writer, paint_state};

/// Process-global mutex that serialises tests touching the
/// `NO_COLOR` / `LS_COLORS` environment variables. Without it the
/// test harness may run them concurrently and clobber each other.
static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn detect_disables_when_no_color_env_is_set() {
    let _g = ENV_LOCK.lock().unwrap();
    let prev = std::env::var("NO_COLOR").ok();
    // SAFETY: tests serialise on `ENV_LOCK`, so no other thread
    // observes the env mid-flight.
    std::env::set_var("NO_COLOR", "1");
    let cfg = detect(false);
    assert!(!cfg.enabled(), "NO_COLOR=1 must disable styling");
    // Restore prior state.
    match prev {
        Some(v) => std::env::set_var("NO_COLOR", v),
        None => std::env::remove_var("NO_COLOR"),
    }
}

#[test]
fn detect_disables_when_global_no_color_flag_is_set() {
    let _g = ENV_LOCK.lock().unwrap();
    let prev = std::env::var("NO_COLOR").ok();
    std::env::remove_var("NO_COLOR");
    // The `--no-color` flag must trump everything else, including a
    // tty stdout. We use `detect_for_writer(true, true)` so the
    // isatty probe is replaced with `force_enabled = true` — proving
    // the flag bites even when the terminal is otherwise willing.
    let cfg = detect_for_writer(true, true);
    assert!(!cfg.enabled(), "--no-color must disable styling");
    if let Some(v) = prev {
        std::env::set_var("NO_COLOR", v);
    }
}

#[test]
fn detect_for_writer_disables_when_force_enabled_is_false() {
    let _g = ENV_LOCK.lock().unwrap();
    let prev = std::env::var("NO_COLOR").ok();
    std::env::remove_var("NO_COLOR");
    // Simulates "stdout is not a terminal" — the writer-aware detect
    // takes the isatty answer as a parameter, and `false` mirrors the
    // pipe / capture case.
    let cfg = detect_for_writer(false, false);
    assert!(
        !cfg.enabled(),
        "writer-aware detect must disable when force_enabled is false"
    );
    if let Some(v) = prev {
        std::env::set_var("NO_COLOR", v);
    }
}

#[test]
fn ls_colors_parser_accepts_canonical_palette() {
    use umbod::ux::color::parse_ls_colors_str;
    let raw = "di=01;34:fi=00:*.rs=38;5;208:bogus";
    let parsed = parse_ls_colors_str(raw);
    assert_eq!(parsed.get("di").map(String::as_str), Some("01;34"));
    assert_eq!(parsed.get("fi").map(String::as_str), Some("00"));
    assert_eq!(parsed.get("*.rs").map(String::as_str), Some("38;5;208"));
    assert!(
        !parsed.contains_key("bogus"),
        "entries without `=` must be skipped"
    );
}

#[test]
fn paint_state_emits_plain_text_when_disabled() {
    use umbod::ux::color::ColorConfig;
    let cfg = ColorConfig::disabled();
    let s = paint_state(TopicState::Active, &cfg);
    assert_eq!(s, "active");
    let s = paint_state(TopicState::NeedsPiReview, &cfg);
    assert_eq!(s, "needs-pi-review");
    assert!(
        !s.contains('\x1b'),
        "disabled config must not emit ANSI escapes: {s:?}"
    );
}

#[test]
fn paint_state_emits_green_for_active_when_enabled() {
    let _g = ENV_LOCK.lock().unwrap();
    let prev = std::env::var("NO_COLOR").ok();
    std::env::remove_var("NO_COLOR");
    let cfg = detect_for_writer(false, true);
    assert!(cfg.enabled(), "force_enabled=true must enable styling");
    let painted = paint_state(TopicState::Active, &cfg);
    assert!(
        painted.contains("\x1b[32m"),
        "Active must paint with SGR 32 (green): {painted:?}"
    );
    assert!(
        painted.ends_with("\x1b[0m"),
        "every painted string must terminate with the reset escape"
    );
    if let Some(v) = prev {
        std::env::set_var("NO_COLOR", v);
    }
}

#[test]
fn paint_state_palette_matches_design_plan() {
    let _g = ENV_LOCK.lock().unwrap();
    let prev = std::env::var("NO_COLOR").ok();
    std::env::remove_var("NO_COLOR");
    let cfg = detect_for_writer(false, true);
    // (state, expected SGR)
    let cases = [
        (TopicState::Active, "32"),
        (TopicState::NeedsPiReview, "33"),
        (TopicState::PiReviewed, "36"),
        (TopicState::Blocked, "31"),
        (TopicState::Stalled, "31"),
        (TopicState::Paused, "90"),
        (TopicState::Closed, "90"),
    ];
    for (state, sgr) in cases {
        let painted = paint_state(state, &cfg);
        let prefix = format!("\x1b[{sgr}m");
        assert!(
            painted.starts_with(&prefix),
            "state {state:?} must paint with SGR {sgr}: got {painted:?}"
        );
    }
    if let Some(v) = prev {
        std::env::set_var("NO_COLOR", v);
    }
}
