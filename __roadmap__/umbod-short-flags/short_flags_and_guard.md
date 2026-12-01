# Short Flags And Guard

**Goal**: Add the locked short flags to `src/cli.rs` and one guard that keeps every letter bound to one long name across the CLI.
**Pre-conditions**:
- [x] Campaign Gotchas hold the locked letter table, the exclusions and the test plan
- [x] Baseline at `52558e3`: 1477 passed, 0 failed; clippy 4 warnings
**Success Gates**:
- ✅ `bash __roadmap__/umbod-short-flags/help_letters.sh skills/umbod/scripts/umbod/target/debug/umbod` exits 0 (run from the worktree root after `cargo build`) [run]
- ✅ `cargo test --no-fail-fast` reports 0 `test result: FAILED`; `cargo clippy --all-targets` reports exactly the 4 baseline warnings [run]
- ✅ The leaf report quotes the guard's failure message under injection (1) and under injection (2), and the probe's answer with clap's panic text [behavioral]
- ✅ `git diff <dispatch-base>..HEAD --stat` touches only `skills/umbod/scripts/umbod/src/cli.rs` [static]
**Probe record (2026-12-01)**: No for the pre-change tests, which build only the invoked subcommand (clap asserts lazily); yes once the full tree is built, which the guard does: `Command ask: Short option names must be unique for each argument, but '-p' is in use by both 'priority' and 'project'` (clap_builder 4.6.0, `debug_asserts.rs:125`). Decision: no within-command assertion; the guard's root `.build()` reaches clap's assert, seen red as a third injection. Guard failure texts: (1) `short -t maps to several long names: {"recursive": ["umbod discover"], "topic": [...]}`; (2) `long --topic carries different shorts: {None: ["umbod search-reports"], Some('t'): [...]}`. Tests 1479 passed (cli.rs compiles into the lib and bin test binaries, so the guard runs twice).
**References**: [Campaign Gotchas](README.md) — the locked table, exclusions and test plan; [R01 plan](/Users/hacker/.claude/plans/system-reminder-you-are-operating-happy-hennessy.md) — inventory with per-argument reasons

## Step 1: Add the short flags
**Goal**: Every argument in the locked table gets its letter; help strings that list flags name the new shorts.
**Implementation Logic**:
In `src/cli.rs` add `short = '<letter>'` to each site in Gotchas' "New shorts" (globals in `struct Cli`; `-A` on the 10 `author` fields; the rest per command). Keep every exclusion long. Do not flatten `author` into a shared struct. Update text that enumerates flags so it stays true: the `Cli` struct doc comment (global flags list), `Questions`' doc comment and `long_about` (`-t/-i/--status/--show` → `-t/-i/-s/--show`, `--full` → `-f/--full`), and any other `long_about` naming a flag that now has a short where it lists shorts for siblings. Do not reword anything else. Do not reformat the file (it is not fmt-clean).
**Deliverables**: `skills/umbod/scripts/umbod/src/cli.rs` — `short` attributes on `Cli::{project, directory, format}`, on every `author` field, and on `Status::detailed`, `Next::explain`, `Log::cycle`, `SearchReports::topic`, `Inbox::append`, `Questions::{status, full}`, `FinishCycle::{outcome, next_decision}`, `Discover::recursive`
**Consistency Checks**: `cargo build && bash ../../../../__roadmap__/umbod-short-flags/help_letters.sh target/debug/umbod` from the crate dir (expected: PASS)
**Commit**: `feat(cli): add short flags for common arguments`

## Step 2: Probe clap, then guard letter coherence across the CLI
**Goal**: One unit test fails when a letter maps to two long names, or a long name to two different shorts.
**Implementation Logic**:
PROBE first (no commit): does clap's own `debug_asserts::assert_app` catch a collision between a global and a command flag in a `cargo test` build? Temporarily add `short = 'p'` to ask's `--priority` (the global `--project` already has `-p` after Step 1) and run `cargo test --lib cli::`. Record whether it panics with "Short option names must be unique" and the exact message, then revert. Yes → the guard leaves within-command collisions to clap. No → STOP and report to the coordinator before writing the guard (it would gain a within-command assertion).
In the existing `#[cfg(test)] mod tests` of `src/cli.rs`, add `short_flags_map_one_letter_to_one_long_name`: `let mut cmd = <Cli as clap::CommandFactory>::command(); cmd.build();` then walk `cmd` and every subcommand recursively (`get_subcommands`), over `get_arguments()` (after `build()` these include the propagated globals). Collect `BTreeMap<char, BTreeMap<String /*long*/, Vec<String /*command path*/>>>` and `BTreeMap<String /*long*/, BTreeMap<Option<char>, Vec<String>>>`; skip arguments with no long name (positionals). Assert both inner maps have exactly one key; on failure the message names the letter or long name and lists the commands on each side. Expected values come from the rule, not from the code: the test holds no copy of the letter table.
Seen red, recorded in the leaf report with each failure message, each reverted:
(1) `short = 't'` on discover `--recursive` → letter `t` with two long names.
(2) remove `short = 't'` from search-reports `--topic` (the pre-change state) → long `topic` with `Some('t')` and `None`.
**Deliverables**: `skills/umbod/scripts/umbod/src/cli.rs` — test fn `short_flags_map_one_letter_to_one_long_name` in `mod tests`
**Consistency Checks**: `cargo test --lib short_flags_map_one_letter_to_one_long_name` (expected: PASS)
**Commit**: `test(cli): guard one long name per short flag across commands`
