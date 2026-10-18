//! Help-output smoke tests for the `umbod` CLI, plus documented-example
//! fidelity guards over `docs/cli.md`.
//!
//! The help-smoke tests validate that `umbod --help` plus
//! `umbod <subcmd> --help` for every subcommand exit 0 and produce
//! non-empty stdout. This catches clap derive mistakes (duplicate names,
//! malformed enum tags, broken help-heading attributes) without exercising
//! any business logic.
//!
//! Each test spawns the `umbod` binary Cargo builds for this test run
//! (`CARGO_BIN_EXE_umbod`), so `cargo test` is self-contained.
//!
//! ## Documented-example fidelity
//!
//! `docs/cli.md` is this crate's other documented surface: every
//! `**Examples**:` block is a verbatim capture of real `umbod` output
//! (see `examples/regen_docs.rs`). Nothing re-checks that capture stays
//! honest as the renderer and the doc evolve independently, so this file
//! also owns that guard:
//!
//! - [`docs_cli_md_has_no_retired_glyph`] asserts no line in `docs/cli.md`
//!   contains a glyph from [`umbod::ux::render::doc::RETIRED_GLYPHS`] — the
//!   same constant the human renderer's own tests assert against, so the
//!   renderer and the doc can never silently drift onto two different
//!   "retired" lists.
//! - [`docs_cli_md_mutating_examples_have_gutter`] asserts every mutating
//!   command's example output opens with the `▏ ` (U+258F + space) gutter
//!   the canon requires.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use umbod::ux::render::doc::RETIRED_GLYPHS;

/// Invoke `umbod <args...>` and return (exit-success, stdout-len).
fn run(args: &[&str]) -> (bool, usize) {
    let output = Command::new(common::umbod_bin())
        .args(args)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build --release` first");
    let success = output.status.success();
    (success, output.stdout.len())
}

/// Assert that `umbod <args...> --help` exits 0 with non-empty stdout.
fn assert_help_renders(args: &[&str]) {
    let mut argv: Vec<&str> = args.to_vec();
    argv.push("--help");
    let (ok, stdout_len) = run(&argv);
    assert!(
        ok,
        "umbod {:?} --help exited non-zero (expected 0)",
        args
    );
    assert!(
        stdout_len > 0,
        "umbod {:?} --help produced empty stdout",
        args
    );
}

/// The full set of subcommand names exercised by [`subcommand_help_renders`].
///
/// Listed inline (rather than parsed from `--help`) so a clap regression that
/// silently drops a subcommand fails the test instead of shrinking the
/// expectation.
const SUBCOMMANDS: &[&str] = &[
    // PI lifecycle
    "init",
    "pause",
    "resume",
    "reopen",
    "close",
    "priority",
    // PI read
    "status",
    "show",
    "next",
    "validate",
    "log",
    "search-reports",
    "doctor",
    // PI signaling
    "ack",
    "inbox",
    "questions",
    "answer",
    // LLM cycle
    "diff",
    "begin-cycle",
    "finish-cycle",
    "abort-cycle",
    // LLM signaling
    "ask",
    "inbox-ack",
    // Projects
    "list",
    "project",
    "discover",
];

/// Subcommands whose `docs/cli.md` examples mutate PI/topic state and so
/// open their output with a `▏ <verb> …` summary line (or, for the one
/// deliberate error example under `answer`, a `▏ error[...]` line — same
/// gutter contract, no special-casing).
///
/// Kept as its own list (not inferred from [`SUBCOMMANDS`]) because
/// "mutates state" is a semantic property clap doesn't expose; the two
/// lists are cross-checked in [`docs_cli_md_mutating_examples_have_gutter`]
/// so a renamed verb fails loudly here instead of the lists silently
/// drifting apart.
///
/// `project` and `discover` are deliberately absent even though both
/// have `--confirm`-applied (mutating) examples in `docs/cli.md` §9:
/// their handlers render through the `Document`/`Block::Callout` path
/// (`info:` / `warn:` / `ok:` prefixes), never the older accent-gutter
/// one-liner `pause`/`ack`/`finish-cycle`/etc. use, so none of their
/// captured examples — dry-run or `--confirm` alike — open with `▏ `.
/// Adding either here would make [`docs_cli_md_mutating_examples_have_gutter`]
/// fail against the real, correctly-generated doc.
const MUTATING: &[&str] = &[
    "init",
    "pause",
    "resume",
    "reopen",
    "close",
    "priority",
    "ack",
    "inbox",
    "answer",
    "ask",
    "begin-cycle",
    "finish-cycle",
    "abort-cycle",
    "inbox-ack",
];

#[test]
fn help_smoke_top_level() {
    assert_help_renders(&[]);
}

#[test]
fn help_smoke_version() {
    let (ok, stdout_len) = run(&["--version"]);
    assert!(ok, "umbod --version exited non-zero");
    assert!(stdout_len > 0, "umbod --version produced empty stdout");
}

#[test]
fn help_smoke_each_subcommand() {
    for sub in SUBCOMMANDS {
        assert_help_renders(&[sub]);
    }
}

#[test]
fn help_smoke_subcommand_count() {
    // Hard fail-loud guard: 26 distinct subcommands. The binary exposes
    // 26: v0.11.0 retired `repair` (27 -> 26), after the v0.10.0
    // zoom-ladder campaign added `list` (joining the `project`/`discover`
    // pair the Project API campaign added). The list once omitted
    // `doctor` and the project pair, under-counting at 23 and 24 and
    // never smoke-testing their `--help` -- corrected each time.
    // This count is necessary-not-sufficient: it catches a
    // dropped/duplicated clap variant, but a real mutation test (see
    // `tests/cmd_answer.rs`) is what actually proves a verb works.
    assert_eq!(
        SUBCOMMANDS.len(),
        26,
        "subcommand list drifted from the actual clap surface"
    );
}

/// `umbod repair` and `umbod validate --fix` were retired in v0.11.0:
/// both must now fail at clap's parse step (exit 2, usage error on
/// stderr), never reach a command handler (which would surface an
/// `E_SCHEMA`-style domain error or run a fix).
#[test]
fn help_smoke_retired_repair_and_fix_are_clap_errors() {
    let cases: &[(&[&str], &str)] = &[
        (&["repair", "alpha"], "unrecognized subcommand"),
        (&["validate", "--fix"], "unexpected argument"),
    ];
    for (args, needle) in cases {
        let output = Command::new(common::umbod_bin())
            .args(*args)
            .output()
            .expect("failed to spawn umbod binary");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(2),
            "umbod {args:?} must exit 2 (clap usage error); stderr: {stderr}"
        );
        assert!(
            stderr.contains(needle),
            "umbod {args:?} stderr must carry clap's `{needle}`; got: {stderr}"
        );
        assert!(
            !stderr.contains("E_SCHEMA"),
            "umbod {args:?} must fail in clap, not in a handler; got: {stderr}"
        );
    }
}

// ---------------------------------------------------------------------------
// Documented-example fidelity guards over `docs/cli.md`
// ---------------------------------------------------------------------------

/// Path to `docs/cli.md`, resolved relative to this crate's own manifest
/// directory so the test works regardless of the process's current working
/// directory (the same idiom `tests/e2e_scenarios.rs` uses for `tests/e2e`).
fn cli_md_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("docs").join("cli.md")
}

/// Read `docs/cli.md` whole. Each guard test calls this once rather than
/// sharing a cached copy, since `cargo test` runs tests in separate threads
/// and the file is small.
fn read_cli_md() -> String {
    std::fs::read_to_string(cli_md_path()).unwrap_or_else(|err| {
        panic!(
            "failed to read {}: {err}",
            cli_md_path().display()
        )
    })
}

/// A single `**Examples**:` block's body, as a half-open range of 0-based
/// line indices into the file's `lines()` output (start inclusive, end
/// exclusive).
struct ExampleBlock {
    start: usize,
    end: usize,
}

/// `true` if `line` closes an `**Examples**:` block: the next section
/// heading, a `**See also**` line, or a bare `---` rule.
fn ends_example_block(line: &str) -> bool {
    line.starts_with("**See also**")
        || line.starts_with("### ")
        || line.starts_with("## ")
        || line == "---"
}

/// Scan `lines` for every `**Examples**:` block, returning each one's body
/// range. A block's body starts on the line right after the exact
/// `**Examples**:` marker and runs until [`ends_example_block`] fires (or
/// end of file).
fn find_example_blocks(lines: &[&str]) -> Vec<ExampleBlock> {
    let mut blocks = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        // INDEX: i is bounded by the `i < lines.len()` loop guard above.
        if lines[i] == "**Examples**:" {
            let start = i + 1;
            let mut end = start;
            while end < lines.len() {
                // INDEX: end is bounded by the `end < lines.len()` guard above.
                if ends_example_block(lines[end]) {
                    break;
                }
                end += 1;
            }
            blocks.push(ExampleBlock { start, end });
            i = end;
        } else {
            i += 1;
        }
    }
    blocks
}

/// Test 1 of the doc-fidelity guard (see module docs): `docs/cli.md` must
/// never contain a glyph the output-UX canon retired. Uses
/// [`RETIRED_GLYPHS`] — the same constant `src/ux/render/human.rs`'s own
/// unit tests assert against — so the renderer contract and this doc guard
/// can never silently diverge onto two different "retired" lists.
///
/// `→` (U+2192, the one sanctioned standalone glyph) is not in
/// [`RETIRED_GLYPHS`] and so is never flagged here.
#[test]
fn docs_cli_md_has_no_retired_glyph() {
    let text = read_cli_md();
    let mut offenses: Vec<String> = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        for &glyph in RETIRED_GLYPHS {
            if line.contains(glyph) {
                offenses.push(format!("line {} contains retired glyph `{glyph}`", idx + 1));
            }
        }
    }
    assert!(
        offenses.is_empty(),
        "docs/cli.md contains glyph(s) retired by \
         __canons__/wkas-output-ux/00-tokens_v0.md — status must be a \
         coloured word, never a glyph:\n{}",
        offenses.join("\n")
    );
}

/// Test 2 of the doc-fidelity guard (see module docs): every mutating
/// command's `docs/cli.md` example must carry the `▏ ` (U+258F + space)
/// left-gutter on the first line of its captured output — success
/// summaries and the deliberate `answer … -i Q-001 x` ambiguous-slug error
/// example alike, since `error[E_REFUSED]: …` gets the same gutter
/// treatment and needs no special-casing.
///
/// Scoped to `**Examples**:` blocks only, so prose or `## N. Quick
/// reference` snippets that happen to mention a verb are never scanned.
#[test]
fn docs_cli_md_mutating_examples_have_gutter() {
    // If a verb is ever renamed in the clap surface without updating this
    // file's MUTATING list, fail loudly here instead of the two lists
    // silently drifting apart.
    for &verb in MUTATING {
        assert!(
            SUBCOMMANDS.contains(&verb),
            "MUTATING lists `{verb}`, which is absent from SUBCOMMANDS — \
             was the subcommand renamed without updating this list?"
        );
    }

    let text = read_cli_md();
    let lines: Vec<&str> = text.lines().collect();
    let blocks = find_example_blocks(&lines);

    let mut failures: Vec<String> = Vec::new();

    for block in &blocks {
        let mut i = block.start;
        while i < block.end {
            // INDEX: i is bounded by the `i < block.end <= lines.len()`
            // loop guard above.
            let line = lines[i];
            let Some(rest) = line.strip_prefix("    $ umbod ") else {
                i += 1;
                continue;
            };
            let verb = rest.split_whitespace().next().unwrap_or("");
            if !MUTATING.contains(&verb) {
                i += 1;
                continue;
            }

            let cmd_line_no = i + 1; // 1-based, for reporting

            // Skip backslash line-continuations: advance past every line
            // (including this one) that ends with `\` before looking for
            // the output line.
            let mut cmd_end = i;
            while cmd_end < block.end && lines[cmd_end].ends_with('\\') {
                // INDEX: cmd_end is bounded by the guard immediately above.
                cmd_end += 1;
            }

            let next_idx = cmd_end + 1;
            let gutter_ok = lines
                .get(next_idx)
                .is_some_and(|l| l.starts_with("    \u{258F} "));
            if !gutter_ok {
                let offending = lines.get(next_idx).copied().unwrap_or("<end of block>");
                failures.push(format!(
                    "verb `{verb}` (command at docs/cli.md:{cmd_line_no}): \
                     expected the next line to start with the `    \u{258F} ` gutter, \
                     got {offending:?} (docs/cli.md:{})",
                    next_idx + 1
                ));
            }

            i = cmd_end + 1;
        }
    }

    assert!(
        failures.is_empty(),
        "docs/cli.md mutating examples must open their output with the \
         `\u{258F} ` gutter:\n{}",
        failures.join("\n")
    );
}
