# Begin And Abort Cycle Errors

**Goal**: Convert every untyped error site in `llm/begin_cycle.rs` and `llm/abort_cycle.rs` to its documented `UmbodError` variant, adopting the level-0 seams.
**Pre-conditions**:
- [ ] All four level-0 leaves merged; `From<StatusError>`, `From<TopicsError>` and `commands::shared::find_topic` are available
- [ ] Task worktree created from the integration branch tip, NOT from `main`
**Success Gates**:
- ⬜ `cargo test --test cmd_begin_cycle --test cmd_abort_cycle` passes with an exit-code assertion per converted condition
- ⬜ Zero `fn find_topic` definitions remain in either file
- ⬜ `cargo test --no-fail-fast` reports zero `test result: FAILED`
- ⬜ Every surviving `anyhow!(` in both files is a genuine `Internal` case, listed in the Progress note with a one-line justification
**References**: [R01 §Location Map](../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the per-site inventory for both files

## Step 1: Assert the documented exit codes before fixing anything
**Goal**: Prove each bug exists as an exit-code failure, not a string match.
**Implementation Logic**:
Add one test per condition, using the shared `common::expect_*` helpers from level 0. Conditions in
`begin_cycle.rs`: `--resume`/`--abort-prior` mutual exclusion (InvalidArgument/8, near line 139);
unknown topic slug via the private `find_topic` (NotFound/4, near line 591); orphan cycle without
`--resume`/`--abort-prior` (Refused/7, near line 242); missing `STATUS.md` (NotFound/4, near line 330);
FSM refusal consuming pi-reviewed (Refused/7, near line 335). In `abort_cycle.rs`: unknown topic slug
(NotFound/4, near line 67); aborting an already-tagged cycle (Refused/7, near line 96).
Line numbers are hints from a sweep dated 2026-08-26 — locate each site by its CONDITION and message
text, not by line. If a condition no longer exists or already returns the right code, report it as a
spec defect rather than inventing a test for it.
These must FAIL on the unfixed code, and fail by asserting the exit code — a test that passes here is
either testing the wrong thing or the site was already fixed.
**Deliverables**: `tests/cmd_begin_cycle.rs` and `tests/cmd_abort_cycle.rs` — one `#[test]` per condition named after it, each calling a `common::expect_*` helper
**Consistency Checks**: `cargo test --test cmd_begin_cycle --test cmd_abort_cycle` (expected: FAIL)
**Commit**: `test(llm): assert documented exit codes for begin-cycle and abort-cycle`

## Step 2: Type the refusals and the bad-argument case
**Goal**: Make the policy refusals and the mutually-exclusive-flag error carry their documented variants.
**Implementation Logic**:
Replace each bare `Err(anyhow!(...))` with `Err(UmbodError::Refused(format!(...)).into())` for the
three refusal conditions (begin_cycle orphan cycle, begin_cycle FSM pi-reviewed consume, abort_cycle
tagged cycle) and `UmbodError::InvalidArgument` for the `--resume`/`--abort-prior` exclusion.
Preserve every message string verbatim. Some appear in `docs/cli.md` example captures, and
`regen_docs --check` at depth 2 will fail on any drift.
The FSM site near line 335 wraps an inner error `e` in its message. Keep that interpolation — the
inner diagnostic is what tells the user which transition was illegal.
No source error is involved in these four; they are hand-authored policy strings, so no `From` impl or
mapping helper applies. This is a one-line swap per site.
**Deliverables**: `src/commands/llm/begin_cycle.rs` and `src/commands/llm/abort_cycle.rs` — refusal and invalid-argument sites returning typed variants
**Consistency Checks**: `cargo test --test cmd_begin_cycle --test cmd_abort_cycle` (expected: FAIL)
**Commit**: `fix(llm): return E_REFUSED and E_ARGUMENT on begin-cycle and abort-cycle policy paths`

## Step 3: Adopt the shared lookup and the typed conversions
**Goal**: Route the resource-resolution failures through the level-0 seams instead of local copies.
**Implementation Logic**:
Delete the private `fn find_topic` in `begin_cycle.rs` (near line 591) and the inlined equivalent in
`abort_cycle.rs` (near line 67); call `crate::commands::shared::find_topic` instead.
Convert the `enumerate_topics` sites (`begin_cycle.rs` near 144, `abort_cycle.rs` near 62) from
`.with_context(...)` to `.map_err(UmbodError::from)?`, and the `parse_status` site
(`begin_cycle.rs` near 330) likewise.
Write `.map_err(UmbodError::from)?` explicitly. A bare `?` will NOT use the new impls: these fns
return `anyhow::Result`, so `?` resolves anyhow's blanket `From` and silently keeps today's broken
E_INTERNAL behaviour. If a site compiles and the test still fails, this is the first thing to check.
Dropping `.with_context(...)` loses its message. Confirm the typed variant's own message carries
enough diagnostic detail; where it does not, keep a `.context(...)` AFTER the `map_err` so the
`UmbodError` stays in the chain for `format_error` to find.
**Deliverables**: `src/commands/llm/begin_cycle.rs` and `src/commands/llm/abort_cycle.rs` — private `find_topic` removed, `shared::find_topic` adopted, `enumerate_topics`/`parse_status` sites converted
**Consistency Checks**: `cargo test --test cmd_begin_cycle --test cmd_abort_cycle` (expected: PASS)
**Commit**: `fix(llm): map begin-cycle and abort-cycle lookup failures to E_NOTFOUND`

## Step 4: Sweep both files and confirm no regression
**Goal**: Account for every remaining untyped site rather than assuming the inventory was complete.
**Implementation Logic**:
Run `colgrep -e "anyhow!\(" src/commands/llm/begin_cycle.rs src/commands/llm/abort_cycle.rs` and
classify every survivor. Legitimate survivors exist — e.g. `begin_cycle.rs`'s "commit_paths:
commit_scoped returned no commit ... this is a caller regression" is self-describedly an internal
invariant, and the PI-file read error near line 618 is an I/O failure, not a lookup miss. Record each
survivor and its justification in the Progress note.
Then run the full suite; it must be green with no test outside these two binaries changing.
**Deliverables**: none (verification only); Progress note listing each surviving `anyhow!` site with its justification
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `chore(llm): account for remaining internal-only error sites in cycle open and abort`
