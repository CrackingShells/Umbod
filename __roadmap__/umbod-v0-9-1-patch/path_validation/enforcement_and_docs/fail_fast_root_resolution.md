# Fail-Fast Root Resolution

**Goal**: `--directory`/`--project` fail fast with two distinguishable typed errors, without breaking `init`/`doctor`/`project`/`discover`.
**Pre-conditions**:
- [ ] `add_shared_path_validation_helper.md` merged — `paths::require_existing_dir` available
**Success Gates**:
- ⬜ `cargo test --test cmd_root_resolution` passes: `init`/`doctor` still succeed against a fresh `__threads__/`-less directory; every other command now rejects a missing directory (exit 4) and an uninitialized-but-existing directory (exit 8) distinctly
**References**: plan file `/Users/hacker/.claude/plans/this-is-a-session-idempotent-orbit.md` — design section 6, including the dedicated chicken-and-egg investigation

## Step 1: Add existence check to resolve_project_root
**Goal**: Every branch of `resolve_project_root` fails fast on a missing/non-directory target.
**Implementation Logic**:
In `src/main.rs`'s `resolve_project_root` (lines ~259-293), after resolving `--project`/`--directory`/cwd to a `PathBuf`, call `paths::require_existing_dir` on the result and map its error to `UmbodError::NotFound(e.to_string())`. This applies uniformly to every branch, including the branches reached by `Init`/`Doctor` — this is safe specifically because the repository root already exists by the time you run `umbod init` there; only the `__threads__/` subdirectory doesn't exist yet, and that's a separate, narrower check added in Step 2. Add tests confirming a nonexistent `--directory` now fails at this point with exit 4, for at least one non-exempt command (e.g. `status`).
**Deliverables**: `src/main.rs` (`resolve_project_root`), `tests/cmd_root_resolution.rs` (new nonexistent-directory rejection test)
**Consistency Checks**: `cargo test --test cmd_root_resolution` (expected: PASS)
**Commit**: `fix(main): fail fast when --directory/--project resolves to a missing path`

## Step 2: Add the __threads__ gate at dispatch, carved out for init/doctor/project/discover
**Goal**: Every command except `init`/`doctor`/`project`/`discover` also requires the resolved root to be a genuine umbod project.
**Implementation Logic**:
At the dispatch gate in `src/main.rs` (~line 353), which currently does `let root = if matches!(args.command, Command::Project{..} | Command::Discover{..}) { None } else { Some(resolve_project_root(&args)?) };`, add a second check after a successful `resolve_project_root`: for every command NOT in `{Init, Doctor, Project, Discover}`, call `topics::is_umbod_project` on the resolved root and, if false, return `UmbodError::InvalidArgument(format!("`{}` is not an umbod project (no __threads__/ found)", root.display()))`. This must NOT run for `Init`/`Doctor` — confirmed this session that both go through `resolve_project_root` but must run before `__threads__/` exists (`init` is literally the command that creates it; `doctor`'s own contract per its module doc never depended on `__threads__/`). If the actual dispatch code no longer matches this shape, report that as a spec defect rather than force-fitting the change. Add tests: `init` and `doctor` still succeed against a fresh, `__threads__/`-less directory (regression on existing `tests/cmd_root_resolution.rs` fixtures); `status` (or similar) now rejects an existing-but-uninitialized `--directory` with exit 8, distinctly from Step 1's exit 4; a `--project NAME` whose registered path has lost its `__threads__/` is also rejected with exit 8. Any new test fixture stays inline in `tests/cmd_root_resolution.rs`, not in `tests/common/`.
**Deliverables**: `src/main.rs` (dispatch gate), `tests/cmd_root_resolution.rs` (init/doctor regression + new exit-8 tests)
**Consistency Checks**: `cargo test --test cmd_root_resolution` (expected: PASS)
**Commit**: `fix(main): require a genuine umbod project for every command except init/doctor/project/discover`

## Step 3: Full regression
**Goal**: Confirm no regressions across the whole command surface, since this touches the single most universally-reached code path in the CLI.
**Implementation Logic**:
Run the full test suite and the full e2e suite.
**Deliverables**: none (verification only)
**Consistency Checks**: `cargo test && for f in tests/e2e/*.sh; do bash "$f" || exit 1; done` (expected: PASS)
**Commit**: `chore(main): verify no regressions from fail-fast root resolution`
