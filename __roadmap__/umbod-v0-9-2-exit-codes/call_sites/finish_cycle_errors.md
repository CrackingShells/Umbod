# Finish Cycle Errors

**Goal**: Convert every untyped error site in `llm/finish_cycle.rs` to its documented `UmbodError` variant.
**Pre-conditions**:
- [ ] All four level-0 leaves merged
- [ ] Task worktree created from the integration branch tip, NOT from `main`
**Success Gates**:
- ⬜ `cargo test --test cmd_finish_cycle --test cycle_lifecycle` passes with an exit-code assertion per converted condition
- ⬜ The inlined topic lookup near line 210 is replaced by `shared::find_topic`
- ⬜ `cargo test --no-fail-fast` reports zero `test result: FAILED`
- ⬜ Every surviving `anyhow!(` in the file is justified in the Progress note
**References**: [R01 §Location Map](../../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the seven sites in this file

## Step 1: Assert the documented exit codes
**Goal**: Pin each bug as an exit-code failure first.
**Implementation Logic**:
Conditions: `--outcome escalated` without `--escalation-reason` (Refused/7, near line 200); unknown
topic slug (NotFound/4, near line 210); no cycle directory for the topic (NotFound/4, near line 232);
missing/unreadable `STATUS.md` on the two read paths (NotFound/4, near lines 334 and 710); per-topic
flock contention (Refused/7, near line 922).
The flock-contention case needs a second process or a held lock to reproduce. If it cannot be tested
deterministically, say so in the Progress note and cover it by unit-testing the error construction
directly rather than writing a flaky concurrency test. Do not write a test that cannot fail.
`finish_cycle.rs` is 1529 lines and holds the largest share of the inventory — locate each site by its
condition and message text, not by the line hints.
Note that the no-cycle-directory case near line 232 is settled as `NotFound`, not `Refused`, because
`docs/cli.md` documents finish-cycle as "4 (E_NOTFOUND): topic / cycle not found". Do not re-litigate.
**Deliverables**: `tests/cmd_finish_cycle.rs` — one `#[test]` per reproducible condition, each using a `common::expect_*` helper
**Consistency Checks**: `cargo test --test cmd_finish_cycle` (expected: FAIL)
**Commit**: `test(llm): assert documented exit codes for finish-cycle failure paths`

## Step 2: Type the two refusals
**Goal**: Make the escalation-reason and lock-contention refusals exit 7.
**Implementation Logic**:
Replace the bare `anyhow!` at both sites with `UmbodError::Refused`. Both are hand-authored policy
strings with no source error, so this is a one-line swap each.
Keep the flock message's interpolated path and inner error `e` — "another `umbod` process is running"
is only actionable with the path it failed to acquire.
Preserve message text verbatim; `docs/cli.md` captures some finish-cycle output.
**Deliverables**: `src/commands/llm/finish_cycle.rs` — escalation-reason and flock-contention sites returning `UmbodError::Refused`
**Consistency Checks**: `cargo test --test cmd_finish_cycle` (expected: FAIL)
**Commit**: `fix(llm): return E_REFUSED on finish-cycle escalation and lock-contention paths`

## Step 3: Type the lookups and adopt the seams
**Goal**: Route topic, cycle and STATUS resolution failures to `E_NOTFOUND`.
**Implementation Logic**:
Replace the inlined topic lookup near line 210 with `crate::commands::shared::find_topic`. It keys off
`args.topic` (a struct field) rather than a bare `&str` — pass `&args.topic` and confirm the borrow
still satisfies the surrounding code; the shared helper returns `&Topic` tied to the `topics` slice's
lifetime, so the slice must outlive the binding.
Convert the `enumerate_topics` site (near 205) and both `parse_status` sites (near 334 and 710) to
`.map_err(UmbodError::from)?`. Write it explicitly — a bare `?` keeps today's broken behaviour.
Convert the no-cycle-directory case (near 232) to `UmbodError::NotFound`, keeping its "run
`umbod begin-cycle` first" remediation text, which is the actionable half of the message.
**Deliverables**: `src/commands/llm/finish_cycle.rs` — `shared::find_topic` adopted, `enumerate_topics` and both `parse_status` sites converted, no-cycle-directory returning `NotFound`
**Consistency Checks**: `cargo test --test cmd_finish_cycle --test cycle_lifecycle` (expected: PASS)
**Commit**: `fix(llm): map finish-cycle topic, cycle and STATUS lookups to E_NOTFOUND`

## Step 4: Sweep the file and confirm no regression
**Goal**: Account for every remaining untyped site in the crate's largest command module.
**Implementation Logic**:
Run `colgrep -e "anyhow!\(" src/commands/llm/finish_cycle.rs` and classify each survivor. At least one
is legitimately internal — the "`{rel_path}` at HEAD is not a blob" invariant near line 677 is a
git-tree-shape assertion, not user input. Record every survivor with a justification.
Do NOT touch `commit_close_cycle` (near line 1266). Its multi-file, roadmap-ref staging is explicitly
out of scope; folding it onto `commit_single_file_change` would turn this leaf into a redesign of the
largest file in the crate. If you believe it should be folded in, report it as a finding.
**Deliverables**: none (verification only); Progress note listing surviving `anyhow!` sites with justifications
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `chore(llm): account for remaining internal-only error sites in finish-cycle`
