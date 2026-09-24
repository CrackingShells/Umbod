# Discover Parallel Walk

**Goal**: Make `umbod discover --recursive` walk the tree in parallel (`-j/--jobs`, default `min(4, CPUs)`) and show a live stderr progress line, with the candidate set byte-identical to v0.9.2's sequential walk.
**Pre-conditions**:
- [x] Task branch cut from the integration tip (`fb66435` or later) and baseline `cargo test --no-fail-fast` green in the task worktree
- [x] Campaign README Gotchas read in full — the walk semantics, stderr-only progress and jobs default are locked
**Success Gates**:
- ✅ `cargo test --lib discover::tests::parity` passes with at least 8 fixture cases, each asserting the parallel walk equals the retained walkdir reference oracle for jobs ∈ {1, 2, 4, 8} (0 such tests before this leaf)
- ✅ `cargo test --no-fail-fast` reports 0 `test result: FAILED` and 0 warnings
- ✅ `umbod discover <dir> --recursive -j 0` exits 8 (`E_ARGUMENT`, raised by the handler — NOT clap, whose range rejection would exit 2 and contradict `docs/cli.md` §3's "numeric flag out of range" → 8); `-j 1` and `-j 4` produce byte-identical stdout on the e2e fixture tree
- ✅ With stderr redirected to a file (not a TTY), `umbod discover <dir> --recursive` writes 0 bytes to stderr; `--json` stdout parses as JSON
- ✅ `cargo run --example regen_docs -- --check` passes
- ✅ `walkdir` is still listed in `Cargo.toml` (`search_reports.rs` uses it); `ignore` is added
**References**: [Campaign Gotchas](README.md) — locked walk semantics, progress and jobs rules; [R05 v0.9.0 discover leaf](../project-api/surface/handlers/discover_command.md) — why the predicate is `is_umbod_project` and why `__threads__` is pruned; `src/commands/discover.rs:203` — `candidate_dirs`, the function being replaced

## Step 1: Retain the walkdir walk as a test oracle and write the parity suite
**Goal**: Make "same candidates as before" a machine-checked property, not a claim.
**Implementation Logic**:
In `src/commands/discover.rs`'s `#[cfg(test)] mod tests`, copy today's recursive walkdir branch of `candidate_dirs` verbatim into a test-only `fn reference_candidate_dirs(path: &Path) -> Vec<PathBuf>` (the oracle — it must stay byte-for-byte the v0.9.2 logic, including `strip_leading_dot_slash` and the final sort). Add a `mod parity` whose tests call the NOT-YET-EXISTING `candidate_dirs_recursive(path, jobs)` and assert equality with the oracle for jobs ∈ {1, 2, 4, 8}. Fixture trees (tempdir), at least:
1. nested projects (a project root inside another project's non-`__threads__` subdir — both found);
2. `__threads__` pruning (a `__threads__/child/__threads__` must not surface `__threads__/child` as a candidate);
3. dot-dirs below the root pruned (`.git`, `.venv/x/__threads__`);
4. the ROOT itself dot-prefixed (e.g. `tmp/.hidden-root`) — must still be walked;
5. a symlink to a directory below the root — not followed, not listed;
6. the ROOT given as a symlink to a directory (walkdir follows root links by default — check whether `ignore` does too; if they diverge, that is the most likely silent regression in this leaf);
7. an unreadable subdirectory (`chmod 000`, restore in a drop guard) — skipped silently, siblings still found;
8. a relative root `.`/`./sub` — `./` stripping identical;
9. a wide tree (e.g. 200 sibling dirs × 3 levels) so thread interleaving actually happens.
Expected state: FAIL (compile error — `candidate_dirs_recursive` does not exist yet).
**Deliverables**: `src/commands/discover.rs` — `#[cfg(test)] fn reference_candidate_dirs`, `mod parity` with tests `parity_nested_projects`, `parity_threads_pruning`, `parity_dot_dirs_pruned`, `parity_dot_root_walked`, `parity_symlink_not_followed`, `parity_symlink_root`, `parity_unreadable_subdir_skipped`, `parity_relative_root_stripping`, `parity_wide_tree`
**Consistency Checks**: `cargo test --lib discover::tests::parity` (expected: FAIL)
**Commit**: `test(discover): pin walk parity against the v0.9.2 walkdir oracle`

## Step 2: Parallel walk and `-j/--jobs`
**Goal**: Replace the sequential recursive walk with `ignore`'s parallel walker, one code path for every jobs value.
**Implementation Logic**:
1. `Cargo.toml`: add `ignore` (current 0.4.x). Keep `walkdir`.
2. `src/commands/discover.rs`: new `fn candidate_dirs_recursive(path: &Path, jobs: usize) -> Vec<PathBuf>` using `ignore::WalkBuilder::new(path)` with `.standard_filters(false)` (no gitignore/hidden/parents semantics — pruning is ours), `.follow_links(false)`, `.threads(jobs)`, `.filter_entry(...)` reproducing the oracle rule (`depth() == 0 || name is non-UTF-8 || (!starts_with('.') && != THREADS_DIR)`), then `.build_parallel().run(...)`: each visitor pushes directory entries (`file_type().is_some_and(|ft| ft.is_dir())`) into a shared `Mutex<Vec<PathBuf>>` and skips `Err` entries silently. After the run: `strip_leading_dot_slash` each, `sort()`. `candidate_dirs(path, recursive, jobs)` calls it for the recursive case; the non-recursive branch is unchanged.
3. If Step 1's `parity_symlink_root` shows `ignore` treats a symlinked root differently from walkdir, resolve it inside `candidate_dirs_recursive` (e.g. canonicalise-or-follow the root only) so parity holds — and describe what you did in the commit body.
4. `src/cli.rs`: `Discover { jobs: Option<u16> }` via `#[arg(short = 'j', long = "jobs")]` — NO clap `.range(1..)`: clap usage errors exit 2 (measured), but `docs/cli.md` §3 documents "numeric flag out of range" as `E_ARGUMENT`/8. Reject `0` in `discover::run` with `UmbodError::InvalidArgument("--jobs must be at least 1")`. Help text states the default `min(4, available CPUs)` and that it only affects `--recursive`.
5. `src/main.rs` / `discover::run`: resolve the default with `fn default_jobs() -> usize` = `std::thread::available_parallelism().map_or(1, |n| n.get().min(4))`; pass it through.
**Deliverables**: `Cargo.toml` — `ignore` dependency; `src/commands/discover.rs` — `candidate_dirs_recursive`, `default_jobs`, `candidate_dirs(path, recursive, jobs)`; `src/cli.rs` — `Discover::jobs`; `src/main.rs` — jobs passed to `discover::run`
**Consistency Checks**: `cargo test --lib discover::tests::parity` (expected: PASS); `cargo test --test cmd_discover` (expected: PASS)
**Commit**: `feat(discover): walk the tree in parallel with -j/--jobs (default 4)`

## Step 3: Stderr progress line
**Goal**: Show the scan is alive on long walks without ever touching stdout or non-interactive output.
**Implementation Logic**:
1. New `src/ux/progress.rs` (registered in `src/ux/mod.rs`): `pub struct ProgressLine` with `pub fn start(enabled: bool, render: impl Fn() -> String + Send + 'static) -> ProgressLine` and a test seam `start_with_writer(enabled, writer: Box<dyn Write + Send>, delay: Duration, render)`. When enabled it spawns one thread that waits the initial delay (250 ms in production), then every 100 ms writes `\r\x1b[2K{render()}` and flushes. `pub fn finish(self)` stops the thread, writes a single `\r\x1b[2K` ONLY if anything was drawn, and joins. `impl Drop` does the same, so every early-return/error path leaves a clean line. Disabled → no thread, no bytes.
2. `discover::run`: `enabled = mode == OutputMode::Human && std::io::stderr().is_terminal()` and only for `--recursive`. Share two `Arc<AtomicU64>` counters (dirs visited, projects found) with the walker visitors; the render closure prints words only, no glyphs (R04 canon): `scanning: 48,213 dirs, 3 projects found` (thousands separators via a small local `fn group_thousands(u64) -> String`). Counting projects in the visitor may call `is_umbod_project` on the visited dir — one cheap stat; acceptable. Call `finish()` before `emit_view` writes the result.
3. Tests: unit-test `ProgressLine` with an in-memory writer and a 0 ms delay (draws, then finish leaves the clear sequence last; disabled writes nothing; dropping without finish still clears). Integration test in `tests/cmd_discover.rs`: run `discover <fixture> --recursive` with piped stderr and assert stderr is empty; run with `--json` and assert stdout parses.
**Deliverables**: `src/ux/progress.rs` — `ProgressLine`, `ProgressLine::start`, `ProgressLine::start_with_writer`, `ProgressLine::finish`, `impl Drop for ProgressLine`; `src/commands/discover.rs` — counters wired into the visitor, `group_thousands`; `tests/cmd_discover.rs` — `discover_recursive_writes_nothing_to_non_tty_stderr`, `discover_recursive_json_stdout_parses`
**Consistency Checks**: `cargo test --lib progress` (expected: PASS); `cargo test --test cmd_discover` (expected: PASS)
**Commit**: `feat(discover): show a live scanning line on stderr during recursive walks`

## Step 4: Document `--jobs` and progress; pin cross-process parity in e2e
**Goal**: Docs and the shell harness reflect the new flag and the stdout/stderr contract.
**Implementation Logic**:
1. `docs/cli.md` §9 `### umbod discover`: add `-j, --jobs <N>` to Synopsis and Flags (default, range, recursive-only), and a Behavior paragraph: the progress line appears only on an interactive stderr in human mode, never in `--json`/`--format llm` or when piped; stdout content is independent of `-j`. Do not touch the `list` rows/sections (owned by the sibling `list_command` leaf).
2. `tests/e2e/07_project_discover.sh`: APPEND at the end of the file (the sibling leaf also appends — keep your block self-contained so the conflict is purely additive): build a small nested fixture tree, run `discover <tree> --recursive -j 1` and `-j 4` capturing stdout to two files and stderr to a third; assert the stdouts are byte-identical (`cmp`) and stderr is empty; assert `-j 0` exits 8.
3. Regenerate docs (`cargo build --release && cargo run --example regen_docs -- --write`) only if an Examples block changed; then `--check`.
**Deliverables**: `docs/cli.md` — `--jobs` flag and progress paragraph under `### umbod discover`; `tests/e2e/07_project_discover.sh` — appended jobs-parity block
**Consistency Checks**: `cargo build --release && bash tests/e2e/07_project_discover.sh target/release/umbod` (expected: PASS); `cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(cli): document discover --jobs and the stderr progress line`
