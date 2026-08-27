# PI Read Errors

**Goal**: Type the enumeration and lookup failures in the PI read commands, including the `umbod status` I/O gap that currently returns `E_INTERNAL` where `E_IO` is documented.
**Pre-conditions**:
- [ ] All four level-0 leaves merged; `From<TopicsError>`, `From<ValidateError>` and `shared::find_topic` are available
- [ ] Task worktree created from the integration branch tip, NOT from `main`
**Success Gates**:
- ⬜ `cargo test --test cmd_show --test cmd_dashboard --test cmd_validate` passes with exit-code assertions
- ⬜ A permission failure mid-`__threads__/` walk surfaces as `E_IO` (6) through `umbod status`, not `E_INTERNAL`
- ⬜ The inlined topic lookup in `show.rs` is replaced by `shared::find_topic`
- ⬜ `cargo test --no-fail-fast` reports zero `test result: FAILED`
**References**: [R01 §Location Map](../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the systemic `TopicsError` gap and the `repair.rs` lookup that is NOT the shared pattern

## Step 1: Assert the documented exit codes
**Goal**: Pin the read-path failures, including the silent one.
**Implementation Logic**:
Conditions: unknown topic slug via `show.rs`'s inlined lookup (NotFound/4, near 439); a `TopicsError`
from `enumerate_topics` in `status.rs` (near 341), `next.rs` (near 214) and `show.rs` (near 433);
`repair.rs`'s topic-not-found (NotFound/4, near 191) and its `validate_project` failure (near 186).
The `umbod status` I/O case is the important one and the reason this leaf is adversarially reviewed: a
permission error part-way through the `__threads__/` walk currently exits 15 while `docs/cli.md`
documents `E_IO`/6. Its failure is SILENT — the command prints a plausible-looking error and the wrong
code. Build a fixture that makes the walk fail (e.g. a topic directory with mode 000). If the platform
makes that unreliable, say so and unit-test the `From<TopicsError>` I/O arm directly instead of writing
a test that cannot fail.
`TopicsError::ThreadsRootMissing` is a separate condition from `Io` — assert both, since they map to
different variants (NotFound vs IoError).
**Deliverables**: `tests/cmd_show.rs`, `tests/cmd_dashboard.rs`, `tests/cmd_validate.rs` — `#[test]` cases per condition using the shared `common::expect_*` helpers
**Consistency Checks**: `cargo test --test cmd_show --test cmd_dashboard` (expected: FAIL)
**Commit**: `test(pi): assert documented exit codes on the PI read paths`

## Step 2: Adopt the typed conversions and the shared lookup
**Goal**: Close the 4-site `enumerate_topics` gap in this leaf's files and delete the inlined lookup.
**Implementation Logic**:
Convert the `enumerate_topics` sites in `status.rs`, `next.rs` and `show.rs` from `.with_context(...)`
to `.map_err(UmbodError::from)?`. Write it explicitly — a bare `?` resolves anyhow's blanket `From` and
silently preserves today's E_INTERNAL.
Replace `show.rs`'s inlined lookup (near 439, inside `build_show_view`) with
`crate::commands::shared::find_topic`. It takes a `topic_slug` parameter rather than `slug`; the
shared helper's signature is `(&[Topic], &str)`, so only the argument name differs.
`next.rs` selects rather than looks up a named slug — confirm whether a `TopicsError` there should be
`NotFound` or `IoError` per the `From` impl, and do not add a topic-not-found path where the command
has no named topic to miss.
**Deliverables**: `src/commands/pi/{status,next,show}.rs` — `enumerate_topics` sites converted; `src/commands/pi/show.rs` — inlined lookup replaced by `shared::find_topic`
**Consistency Checks**: `cargo test --test cmd_show --test cmd_dashboard` (expected: PASS)
**Commit**: `fix(pi): map topic-enumeration failures to their documented E_IO and E_NOTFOUND codes`

## Step 3: Fix `repair.rs` — which is NOT the shared lookup pattern
**Goal**: Type `repair`'s two failures without forcing them through the wrong helper.
**Implementation Logic**:
R02 lists `repair.rs:188` among nine "duplicated `find_topic`" sites. IT IS NOT ONE. It filters an
already-computed `Vec<ValidationReport>` on `ValidationReport.topic`, returns `&ValidationReport`, and
never calls `enumerate_topics`. The identical error message is a coincidence.
So: do NOT call `shared::find_topic` here. Construct `UmbodError::NotFound` locally at that site,
keeping the message wording so no doc example shifts.
Separately, convert `repair.rs`'s `validate_project` call (near 186) to `.map_err(UmbodError::from)?`,
using the new `From<ValidateError>`.
Also adopt `open_repo_on_working_branch` for `repair.rs`'s branch-guard preamble (near 183) — it is one
of the nine strict guard sites, and this leaf owns the file.
Note `docs/cli.md` currently claims `7 (E_REFUSED)` for repair's "nothing to repair" and "violation
outside scope", but both actually exit 0 by design. Do NOT change that behaviour to match the doc — the
depth-2 docs leaf corrects the prose instead. If you think the behaviour is wrong, report it.
**Deliverables**: `src/commands/pi/repair.rs` — local `UmbodError::NotFound` for the report lookup, `validate_project` converted via `From<ValidateError>`, guard preamble adopting `open_repo_on_working_branch`
**Consistency Checks**: `cargo test --test cmd_validate --test cmd_pi_branch_alignment` (expected: PASS)
**Commit**: `fix(pi): type repair's report lookup and validation failures`

## Step 4: Sweep and confirm no regression
**Goal**: Account for survivors on the read paths.
**Implementation Logic**:
Sweep this leaf's four files and justify each survivor. `show.rs`'s "could not discover git repo"
(near 529) is an environment failure, not a lookup miss, and `repair.rs` has two self-labelled
"internal:" invariants — those are expected survivors.
Run the full suite, and confirm `selection_semantics` and `topic_selection` pass, since `next.rs`
changed.
**Deliverables**: none (verification only); Progress note listing survivors with justifications
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `chore(pi): account for remaining internal-only error sites on read paths`
