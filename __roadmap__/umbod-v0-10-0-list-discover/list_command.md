# List Command

**Goal**: Add `umbod list` — the top rung of the `list` → `status` → `show` zoom ladder — showing every registered project's health and how many of its topics need the PI.
**Pre-conditions**:
- [ ] Task branch cut from the integration tip (`fb66435` or later) and baseline `cargo test --no-fail-fast` green in the task worktree
- [ ] Campaign README Gotchas read in full — the `needs-you` definition, `health` values and the no-`build_row_view` rule are locked
**Success Gates**:
- ⬜ `cargo test --test cmd_list` passes with at least 10 tests (0 before this leaf — the file does not exist)
- ⬜ `cargo test --no-fail-fast` reports 0 `test result: FAILED` and 0 warnings
- ⬜ `cargo run --example regen_docs -- --check` passes, with `docs/cli.md` containing a `### umbod list` section whose Examples block is regenerated, not hand-typed
- ⬜ `cargo test --test help_smoke` passes with the subcommand count at 27
- ⬜ `umbod status` and `umbod project --json` output byte-identical to v0.9.2 on the regen_docs sandbox (the regen `--check` gate proves `status`; the `cmd_project` suite proves `project --json`)
- ⬜ No new column called `open-Qs` exists in the `list` table; `needs-you` counts each topic at most once
**References**: [Campaign Gotchas](README.md) — locked design, `needs-you` and `health` definitions; `src/commands/project.rs` — the peer command whose shape (view struct + `to_document` + `emit_view`) this one copies

## Step 1: Write the failing `cmd_list` suite
**Goal**: Pin the behaviour of `umbod list` at the process boundary before it exists.
**Implementation Logic**:
Create `tests/cmd_list.rs`, spawning the binary via `tests/common` (`umbod_bin()`), with a scratch `UMBOD_CONFIG_DIR` per test exactly as `tests/cmd_project.rs` does. Build fixture projects with the existing `tests/common` topic helpers (`arrange_topic` and friends) rather than hand-writing STATUS.md. Cover:
1. empty registry → exit 0, human output names `umbod discover <path> --recursive`, JSON is `[]`;
2. an `ok` project with topics in states `active` (no questions), `active` with ONE SOFT open question, `needs-pi-review`, `stalled`, `paused`, `closed` → `open` = 5 (closed excluded), `needs-you` = 3 (soft-question active + needs-pi-review + stalled; paused and closed never count);
3. a topic that is `needs-pi-review` AND has an open question counts ONCE (no double count);
4. `missing` (registered path deleted after registration), `not-a-project` (`__threads__/` removed after registration), `unreadable` (a topic's STATUS.md frontmatter corrupted) — all three appear as rows alongside an `ok` project, the command exits 0, and each unhealthy row gets a `warn:` callout naming its remedy;
5. `(here)` marker: running with cwd inside a registered project marks that row; running with `--project <name>` marks that row; running from a cwd that is not a project marks no row and does NOT error; the registered path given via a symlink still matches (compare canonicalised paths);
6. JSON shape: array sorted by `name`; every row has keys `name, path, current, health, open, needs_you, open_questions, idle_days, by_state`; for a non-`ok` row the numeric keys and `by_state` are present with value `null` (not absent);
7. human table headers are exactly `project, health, open, needs-you, idle(days), path` — assert no `open-Qs` header.
These tests fail to compile or fail at runtime until Step 2 — that is the expected state for this commit.
**Deliverables**: `tests/cmd_list.rs` — tests including `list_empty_registry_hints_discover`, `list_needs_you_counts_soft_question_and_excludes_paused_closed`, `list_needs_you_counts_topic_once`, `list_unhealthy_projects_do_not_abort`, `list_marks_here_from_cwd_and_project_flag`, `list_here_matches_through_symlink`, `list_json_shape_has_nulls_not_absent_keys`, `list_table_headers_are_dry`
**Consistency Checks**: `cargo test --test cmd_list` (expected: FAIL)
**Commit**: `test(list): pin umbod list behaviour at the process boundary`

## Step 2: Implement `umbod list`
**Goal**: Make the Step 1 suite pass with a view built from existing domain helpers.
**Implementation Logic**:
1. `src/config.rs`: add `ProjectEntry::resolved_path(&self) -> Result<PathBuf>` — absolute paths as-is, relative ones joined onto `config_dir()` — and make `main.rs::resolve_project_root` call it instead of its inline copy (pure refactor; behaviour identical).
2. `src/commands/pi/status.rs`: make `compute_age_days` `pub(crate)`. Do NOT make `build_row_view` a dependency of `list` (see Gotchas: it swallows `count_open` errors and does HANDOFF/stall I/O).
3. New `src/commands/list.rs` (peer of `project.rs`/`discover.rs`, registered in `src/commands/mod.rs`):
   - `pub enum ProjectHealth { Ok, Missing, NotAProject, Unreadable }` serialising kebab-case (`ok`, `missing`, `not-a-project`, `unreadable`);
   - `pub struct ListRowView { name, path, current: bool, health, open: Option<u64>, needs_you: Option<u64>, open_questions: Option<u64>, idle_days: Option<u64>, by_state: Option<BTreeMap<String, u64>>, #[serde(skip)] detail: Option<String> }` — `Option` fields serialise as `null`, never skipped;
   - `#[serde(transparent)] pub struct ListView { rows: Vec<ListRowView> }` so `emit_view`'s JSON path (`JsonRenderer::read_pretty(view)`) emits the bare rows array, matching the array-not-wrapper convention `status` uses; the `(here)` marker lives in each row's `current` field, not on the view;
   - `fn needs_you(state: TopicState, open_questions: usize) -> bool` — `// EXHAUSTIVE:` match: `NeedsPiReview | Stalled | Blocked => true`, `Paused | Closed => false`, `Active | PiReviewed => open_questions > 0`; closed topics are filtered before this is consulted;
   - `fn summarize_project(path: &Path, now: SystemTime) -> ListRowView` — `!exists` → `Missing`; `!is_umbod_project` → `NotAProject`; `enumerate_topics` error or any `crate::questions::count_open` error → `Unreadable` with the error text kept in `detail` for the `warn:` callout; otherwise aggregate `open`, `needs_you`, `open_questions`, `idle_days` (min of `compute_age_days` over non-closed topics), `by_state` (count per stored state, including closed);
   - `ListView::to_document()` — `Block::Table` with headers `project, health, open, needs-you, idle(days), path` (`Field::Id` + `(here)` suffix, `Field::Severity` for health: `ok` good, others bad, `Field::Count`, `Field::Path` abbreviated with `~` in human mode only), then `Block::Callout{Info}` `N registered project(s); M need you`, one `Block::Callout{Warn}` per unhealthy row with its remedy (`umbod project <name> --reassign <path>` or `--remove` for missing/not-a-project; `umbod --project <name> validate` for unreadable), then the line `Zoom in: umbod --project <name> status`; empty registry → `Block::Empty` naming `umbod discover <path> --recursive`;
   - `pub fn run(here: Option<&Path>, mode, color) -> Result<()>` via `emit_view`.
4. `src/cli.rs`: `Command::List` (no flags) with about `"[Shared] List registered projects and what needs you (zoom in: status, then show)"`, ordered first under the Projects help heading; reword `status`'s about to `"Per-topic dashboard of one project (zoom in: show <topic>)"` and `show`'s to name itself the innermost rung. Keep the `[Shared]`/audience tag conventions the neighbours use.
5. `src/main.rs`: `List` joins `Project`/`Discover` in skipping mandatory root resolution and the `__threads__` gate; instead call `resolve_project_root(&args).ok()` and pass it as `here` (a failure only means no `(here)` marker). Match `here` against rows by `std::fs::canonicalize` of both sides.
6. `src/commands/project.rs`: bare human listing only — append one trailing line `Health and attention: umbod list`. JSON output of `umbod project` must stay byte-identical.
If any locked decision proves unimplementable or wrong while coding, STOP and report it as a finding; do not improvise a different design.
**Deliverables**: `src/commands/list.rs` — `ProjectHealth`, `ListRowView`, `ListView`, `ListView::to_document`, `needs_you`, `summarize_project`, `run`; `src/config.rs` — `ProjectEntry::resolved_path`; `src/commands/pi/status.rs` — `pub(crate) fn compute_age_days`; `src/cli.rs` — `Command::List`; `src/main.rs` — `Command::List` dispatch arm; `src/commands/project.rs` — trailing hint on the bare list
**Consistency Checks**: `cargo test --test cmd_list` (expected: PASS); `cargo test --test cmd_project` (expected: PASS)
**Commit**: `feat(list): add umbod list, the cross-project rung of the zoom ladder`

## Step 3: Pin the new subcommand in the smoke and e2e harnesses
**Goal**: Keep the help guard truthful and exercise `list` across real processes against one on-disk registry.
**Implementation Logic**:
In `tests/help_smoke.rs` add `list` to `SUBCOMMANDS` and change the hard count from 26 to 27 (update the explanatory comment). `list` is read-only, so it does NOT join `MUTATING`. In `tests/e2e/07_project_discover.sh`, append a `list` scenario at the end of the existing flow (after projects are registered): `umbod list` from a cwd outside every project exits 0 and shows each registered name; `umbod --project <name> list` marks that row `(here)`; delete one fixture root and re-run — exit still 0, that row reads `missing`; `umbod list --json | jq -e 'length >= 1'` (use `python3 -c` if `jq` is not available in lib.sh conventions — check what the script already uses). Append at the END of the file so the sibling discover leaf's additions conflict only additively.
**Deliverables**: `tests/help_smoke.rs` — `SUBCOMMANDS` including `"list"`, `help_smoke_subcommand_count` asserting 27; `tests/e2e/07_project_discover.sh` — appended `list` scenario
**Consistency Checks**: `cargo test --test help_smoke` (expected: PASS); `cargo build --release && bash tests/e2e/07_project_discover.sh target/release/umbod` (expected: PASS)
**Commit**: `test(list): pin list in help_smoke and the project/discover e2e scenario`

## Step 4: Document `umbod list` and the ladder
**Goal**: Every doc surface that enumerates commands names `list`, with generated examples.
**Implementation Logic**:
1. `docs/cli.md` §1 Quick reference: "Twenty-seven commands"; add a `list` row (Shared) directly above `project`; adjust the `status`/`show` purpose text only if their about strings changed meaning.
2. `docs/cli.md` §9 Projects: add `### umbod list` BEFORE `### umbod project`, with Synopsis / Behavior (the zoom ladder; column meanings; `needs-you` definition; `health` values and remedies; exit 0 unless the registry fails to load) / Flags (global only) / Exit codes / `**Examples**:` block. Update the Contents list if it enumerates sections.
3. `examples/regen_docs.rs::build_examples`: add a `list` capture in the existing Project-API sandbox segment (near the `proj_list_populated` capture at ~line 1270) — at least one populated `umbod list` run — and let `--write` regenerate the `project` examples that now carry the trailing hint. Never hand-edit an Examples block (they are generated; `help_smoke` and `--check` guard them).
4. `skills/umbod/references/umbod-patterns.md` command table (~lines 303-312): add a `umbod list` row (PI, "Cross-project dashboard: health + needs-you per registered project; zoom in with `status`, then `show`") and mention the ladder in the `status` row.
5. `skills/umbod/SKILL.md` ~line 85: name `umbod list` alongside `umbod project`/`umbod discover`.
Run `cargo build --release && cargo run --example regen_docs -- --write`, inspect the diff, then `--check`.
**Deliverables**: `docs/cli.md` — `### umbod list` section and quick-ref row; `examples/regen_docs.rs` — `list` capture in `build_examples`; `skills/umbod/references/umbod-patterns.md` — `umbod list` row; `skills/umbod/SKILL.md` — `umbod list` mention
**Consistency Checks**: `cargo run --example regen_docs -- --check` (expected: PASS); `cargo test --test help_smoke` (expected: PASS)
**Commit**: `docs(cli): document umbod list and the list/status/show zoom ladder`
