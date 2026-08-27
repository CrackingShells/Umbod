# PI Lifecycle Errors

**Goal**: Type every untyped error site across the PI lifecycle commands and adopt both `git_ops` helpers, collapsing the 9-way guard duplication and the duplicated commit routine.
**Pre-conditions**:
- [ ] All four level-0 leaves merged; `open_repo_on_working_branch`, `try_assert_working_branch` and `commit_single_file_change` are available
- [ ] Task worktree created from the integration branch tip, NOT from `main`
**Success Gates**:
- ⬜ `cargo test --test cmd_state_transitions --test cmd_init --test cmd_priority --test cmd_ack` passes with exit-code assertions
- ⬜ `cargo test --test cmd_pi_branch_alignment` passes unchanged, proving the guard refactor preserved behaviour
- ⬜ `commit_state_change` and `commit_priority_change` both delegate to `commit_single_file_change`; neither retains its own staging body
- ⬜ `src/commands/pi/ack.rs` still opens its repo opportunistically and its `cmd_ack` tests pass
- ⬜ `cargo test --no-fail-fast` reports zero `test result: FAILED`
**References**: [R01 §Location Map](../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the init, priority, ack and state_change sites

## Step 1: Assert the documented exit codes
**Goal**: Pin each refusal and lookup bug as an exit-code failure.
**Implementation Logic**:
Conditions in `init.rs`: slug already exists (Refused/7, near 131); branch already exists (Refused/7,
near 157); refusing to overwrite a non-sentinel pre-commit hook (Refused/7, near 171); uncommitted
tracked changes (Refused/7, near 246); slug failing the kebab-case regex via `matcher::validate_slug`
(InvalidArgument/8, near `matcher.rs:82`). In `priority.rs`: missing `STATUS.md` (NotFound/4, near 79);
priority change on a closed topic (Refused/7, near 83). In `ack.rs`: missing `STATUS.md` (NotFound/4,
near 143); ack on closed (Refused/7, near 153); ack on paused (Refused/7, near 160); FSM refusal
(Refused/7, near 185).
Note `state_change.rs`'s missing-`STATUS.md` case is ALREADY correct (`f690266`); do not add a
duplicate test. But a MALFORMED `STATUS.md` currently exits 15 and will exit 2 after the exhaustive
`From<StatusError>` lands — add an `expect_schema_invalid` test for that, since it is a new reachable
code this leaf exposes.
`matcher::validate_slug` is called directly by `init.rs`, unlike `src/commands/project.rs` which
already wraps it in a correct `E_ARGUMENT` mapping. Read that existing wrapper first and match its
approach rather than inventing a second one.
**Deliverables**: `tests/cmd_init.rs`, `tests/cmd_priority.rs`, `tests/cmd_ack.rs`, `tests/cmd_state_transitions.rs` — one `#[test]` per condition using the shared `common::expect_*` helpers
**Consistency Checks**: `cargo test --test cmd_init --test cmd_priority --test cmd_ack` (expected: FAIL)
**Commit**: `test(pi): assert documented exit codes across the PI lifecycle commands`

## Step 2: Adopt the shared branch guard
**Goal**: Replace nine copies of the repo-open-plus-guard preamble with one call each.
**Implementation Logic**:
Convert the strict sites — `pause.rs`, `resume.rs`, `close.rs`, `reopen.rs` (each near line 53-79),
`priority.rs` (near 74), `init.rs` (near 137) — to `open_repo_on_working_branch(root)?`. Two further
strict sites live in leaves owned by siblings (`inbox.rs`, `answer.rs`, `repair.rs`); do NOT edit those
files here.
`ack.rs` near line 138 MUST KEEP its opportunistic form. Use `try_assert_working_branch` there if it
fits, or leave the `if let Ok(repo)` in place. Its open is deliberately tolerant because synthetic-topic
tests use a non-git tempdir — its own comment says so, and making it strict would break `cmd_ack` and
silently disable the gate's error path. This is the single most likely way to break this leaf.
`init.rs` DIVERGES, and the decision is already made — do not re-derive it. Its preamble uses
`"failed to open project repository at \`{}\`"` while the other eight sites use
`"failed to open git repo at \`{}\`"`. The level-0 implementer found this (the leaf spec had claimed all
nine were byte-identical, which was wrong) and built the helper with the eight-site majority wording.
The coordinator verified that NOTHING in `tests/` or `docs/` asserts either string, so: adopt the helper
at `init.rs` and let its wording change to the majority form. Do not add a context-string parameter to
the helper — that would reintroduce the per-caller variation the consolidation exists to remove.
`init.rs` also calls `refuse_on_dirty_main(&repo)?` immediately after the guard. The helper returns the
`Repository`, so keep that call — do not drop it when replacing the preamble.
**Deliverables**: `src/commands/pi/{pause,resume,close,reopen,priority,init}.rs` — preambles replaced by `open_repo_on_working_branch`; `src/commands/pi/ack.rs` — opportunistic open preserved
**Consistency Checks**: `cargo test --test cmd_pi_branch_alignment --test cmd_ack` (expected: PASS)
**Commit**: `refactor(pi): adopt the shared repo-open and branch-guard helper`

## Step 3: Collapse the duplicated commit routine and the inlined status match
**Goal**: Single-source the staging/commit body and delete the hand-inlined `StatusError` inspection.
**Implementation Logic**:
Rewire `commit_state_change` (`state_change.rs:93-138`) and `commit_priority_change`
(`priority.rs:155-203`) onto `commit_single_file_change`, keeping each caller's distinct `.context(...)`
diagnostic so a failure still names which command produced it.
Then delete the 13-line hand-inlined `StatusError` match at `state_change.rs:59-71` and replace it with
`parse_status(&status_path).map_err(UmbodError::from)?`. The `From` impl now covers strictly more than
that block did: the block mapped only `Io`+`NotFound`, leaving malformed frontmatter on exit 15. This
is the deliberate behaviour change recorded in the campaign Gotchas — a malformed `STATUS.md` now
exits 2 (`E_SCHEMA`), which the depth-2 docs leaf documents.
Also convert `state_change.rs`'s "STATUS path is not under worktree root" site (near 108). Judge
whether that is `InvalidArgument` or genuinely `Internal`: it fires only when a caller passes a
foreign path, which is arguably a programming error rather than user input. Either is defensible —
pick one, justify it in the Progress note, and if you conclude it should stay `Internal`, say so
rather than converting it for uniformity.
TWO TEST GAPS INHERITED FROM LEVEL 0 — close them in this step, they are your files now.
(a) NOTHING in the shipped suite covers `try_assert_working_branch` refusing on a REAL repo whose HEAD is
on the wrong branch. All 11 `cmd_ack.rs` tests run via `scaffold_topic_on_main`, i.e. always on the
correct branch, so the only evidence that `ack`'s tolerant path still enforces the gate was a verifier's
throwaway probe. Add a shipped test: real repo, HEAD moved off the working branch, assert it REFUSES.
This is the dangerous direction — a tolerant open that swallowed the refusal too would silently disable
the gate, and the suite would not notice.
(b) No test exercises `commit_single_file_change` with `Some(AuthorOverride)`; the level-0 test passes
`None`. A dropped override silently mis-attributes commits. Both `state_change` and `priority` thread an
`author` parameter, so assert the resulting commit's author matches the override.
Also note the level-0 commit test asserts the staged path is present in the tree but not the blob's byte
content, so it would not catch a staged-empty-file bug in isolation. Cheap to strengthen while you are here.
**Deliverables**: `src/commands/pi/state_change.rs` — delegating commit, inlined `StatusError` match removed; `src/commands/pi/priority.rs` — delegating commit; `src/git_ops.rs` — a `try_assert_working_branch` wrong-branch refusal test and a `commit_single_file_change` author-override test
**Consistency Checks**: `cargo test --test cmd_state_transitions --test cmd_priority` (expected: PASS)
**Commit**: `refactor(pi): delegate state and priority commits to the shared helper`

## Step 4: Type the refusals and the slug argument
**Goal**: Make every PI lifecycle policy refusal exit 7 and the malformed slug exit 8.
**Implementation Logic**:
Convert the four `init.rs` refusals, the `priority.rs` closed-topic refusal and the three `ack.rs`
refusals from bare `anyhow!` to `UmbodError::Refused`. These are hand-authored policy strings with no
source error — a one-line swap each, no mapping involved.
Convert `matcher.rs:82`'s `validate_slug` to return `UmbodError::InvalidArgument`. Check every
`validate_slug` caller: `src/commands/project.rs` already maps it correctly, so returning a typed error
from the function itself may make that wrapper redundant or double-wrapped. Reconcile the two rather
than leaving both.
Convert `priority.rs`'s and `ack.rs`'s `parse_status` sites to `.map_err(UmbodError::from)?`.
Preserve all message text verbatim — several of these appear in `docs/cli.md` example captures.
**Deliverables**: `src/commands/pi/{init,priority,ack}.rs` — refusals returning `UmbodError::Refused`, `parse_status` sites converted; `src/matcher.rs` — `validate_slug` returning `UmbodError::InvalidArgument`
**Consistency Checks**: `cargo test --test cmd_init --test cmd_priority --test cmd_ack` (expected: PASS)
**Commit**: `fix(pi): return E_REFUSED and E_ARGUMENT on PI lifecycle policy paths`

## Step 5: Sweep and confirm no regression
**Goal**: Account for survivors and prove the widest file set in the campaign is still green.
**Implementation Logic**:
Sweep every file this leaf owns with `colgrep -e "anyhow!\("` and justify each survivor in the
Progress note. Then run the full suite.
This leaf touches nine files and both `git_ops` helpers, so it is the most likely to surface a
cross-file regression. Pay particular attention to `cmd_pi_branch_alignment` (the guard) and
`cmd_ack` (the deliberate exception).
**Deliverables**: none (verification only); Progress note listing survivors and confirming the guard/ack results
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `chore(pi): account for remaining internal-only error sites in lifecycle commands`
