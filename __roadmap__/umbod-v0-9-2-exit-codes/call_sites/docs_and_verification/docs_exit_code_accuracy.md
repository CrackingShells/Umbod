# Docs Exit Code Accuracy

**Goal**: Correct all 13 `docs/cli.md` claims that do not match behavior, and document the new `E_SCHEMA` codes the exhaustive `StatusError` mapping makes reachable.
**Pre-conditions**:
- [ ] All seven `call_sites/` leaves merged, so the documented behaviour is final
- [ ] The set of commands whose malformed-file path now returns `E_SCHEMA` is confirmed by running the binary, not predicted
- [ ] `cargo run --example regen_docs -- --check` passes on the integration branch before any prose edit
**Success Gates**:
- ⬜ None of the 13 R03 claims remains; no claim describes a removed feature, a by-design no-op, or an impossible race
- ⬜ Every command whose malformed-file read now returns `E_SCHEMA` documents `2 (E_SCHEMA)`
- ⬜ `cargo run --example regen_docs -- --check` passes against a freshly built release binary
- ⬜ The three round-04 reports are no longer `status: open` and `__reports__/umbod-cli/README.md` records the resolution
- ⬜ Every exit-code claim left in `docs/cli.md` is either backed by a test or was verified live
**References**: [R03 docs accuracy notice](../../../../__reports__/umbod-cli/04-docs_exit_code_accuracy_notice_v0.md) — the 13 claims grouped by why each is wrong

## Step 1: Delete the four phantom-feature claims
**Goal**: Stop documenting features that were removed or never built.
**Implementation Logic**:
Remove: `init`'s "or slug is reserved" from its `7 (E_REFUSED)` bullet (no reserved-slug logic exists
anywhere); `begin-cycle`'s hard-question hard-block; `begin-cycle`'s topic-state-eligibility gate (only
the `PiReviewed → Active` consume step exists); and `finish-cycle`'s `5 (E_CONCURRENT)` drift-detection
bullet.
These are corrected as prose, NOT built. Building any would be a `feat` commit, which git-cliff bumps to
minor and breaks the v0.9.2 target. `finish-cycle`'s drift detection was additionally removed on purpose
— that module's own doc comment says so — and rebuilding it would reverse a past decision.
Before deleting each one, confirm the feature really is absent by reading the named module. A claim that
turns out to be implemented is a spec defect: report it instead of deleting the documentation for
working behaviour.
`finish-cycle`'s `E_CONCURRENT` bullet is the largest edit; check whether removing it leaves any other
part of that section referring to drift detection.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md` — reserved-slug clause, both begin-cycle claims and the finish-cycle `E_CONCURRENT` bullet removed
**Consistency Checks**: `cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(cli): remove exit-code claims for removed and never-built features`

## Step 2: Correct the no-op, clap-level and impossible-race claims
**Goal**: Make the remaining nine claims describe what the binary actually does.
**Implementation Logic**:
Five by-design no-ops documented as refusals: `validate --fix` without `--confirm` exits 0 (dry-run
print), not `E_REFUSED`; `repair`'s "nothing to repair" and "violation outside repair scope" both exit 0;
`abort-cycle`'s "no unsealed cycle" exits 0, not `E_NOTFOUND`; `search-reports --topic <nonexistent>`
exits 0 with "no matches", not `E_NOTFOUND`.
Two clap-level: `priority`'s invalid `<LEVEL>` and `finish-cycle`'s invalid `--outcome` both short-circuit
as clap usage errors with exit 2 before reaching `UmbodError`. Document exit 2 as a clap usage error —
and note it is NOT `E_SCHEMA`, which also uses 2. That collision is worth a word in the Exit codes
section so a reader is not misled.
Two impossible races: `inbox`'s and `inbox-ack`'s `E_CONFLICT` claims. `inbox` takes a BLOCKING file
lock, so a racing writer waits rather than being rejected; `inbox-ack`'s `--items` are content-hash ids
with no mechanism to tell "never existed" from "changed since". Remove both.
Verify each of the nine live before editing. R03 was written 2026-08-26 and the call-site leaves have
since changed behaviour — a claim that was wrong then may be right now.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md` — the five no-op claims corrected to exit 0, the two clap cases documented as usage errors with the 2/E_SCHEMA collision noted, both `E_CONFLICT` claims removed
**Consistency Checks**: `cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(cli): correct no-op, clap-level and impossible-race exit-code claims`

## Step 3: Document the new `E_SCHEMA` codes
**Goal**: Close the ownership gap the exhaustive `StatusError` mapping opened.
**Implementation Logic**:
The exhaustive `From<StatusError>` makes a malformed `STATUS.md` return `E_SCHEMA`/2 where it previously
returned `E_INTERNAL`/15. Every command that reads `STATUS.md` on a user-facing path now has a reachable
exit 2 that no section documents.
Determine the affected set BY RUNNING THE BINARY against a fixture with corrupt frontmatter — do not
infer it from the call-site inventory. Candidates include `pause`, `resume`, `close`, `reopen`, `ack`,
`priority`, `begin-cycle`, `finish-cycle`, `show` and `status`, but the actual set is whatever the binary
demonstrates.
SUPERSEDED BY MEASUREMENT — do NOT add a bullet per command. The coordinator probed a corrupt-STATUS.md
fixture against every command: exit 2 comes back from SIXTEEN of them (pause, resume, close, ack,
priority, show, status, next, begin-cycle, reopen, questions, inbox, diff, abort-cycle, log, repair);
only `validate` differs, returning 1 because it reports violations rather than failing to read them.
Sixteen duplicated bullets would be bloat and a drift liability, and the doc's OWN convention rules it
out: `E_INTERNAL`/15 has zero per-command claims and is documented only in §3's taxonomy table. E_SCHEMA
is now equally universal and belongs in the same place — where §3's row for exit 2 already describes it
correctly.
So: add ONE sentence to §3 stating that any command reading topic frontmatter can return 2, and add a
per-command bullet ONLY to `umbod show`, whose table lists just 0 and 4 and would otherwise mislead.
§3 ALSO HAS TWO DEFECTS OF ITS OWN that R03 never examined, because R03 only checked per-command claims:
(A) the exit-3 row's cause reads "Two writers raced on INBOX/QUESTIONS, or a libgit2 ref-update raced" —
but INBOX uses a blocking `lock_exclusive()` and neither inbox.rs nor inbox_ack.rs constructs Conflict at
all. The real producers are begin-cycle, finish-cycle and project (name collision). Rewrite the cause.
(B) the exit-5 row presents "PI edited a file under the LLM's lock window" as a live typical cause, but
nothing constructs ConcurrentEdit. KEEP the row — §3 documents the taxonomy and the variant exists with a
stable code — but mark it currently unreachable instead of describing a cause users might expect.
And state the exit-2 collision in §3: a clap usage error also exits 2 via clap's own process::exit,
never reaching format_error, so the code alone cannot distinguish a malformed file from bad usage.
(e) `umbod show` now returns `E_SCHEMA`/2 on a malformed `QUESTIONS.md` (coordinator fix, routing
`show.rs` through `map_questions_error` like `questions.rs`). Its table currently documents ONLY exits 0
and 4, so this needs the new claim — and check whether it also needs `6 (E_IO)`, since
`map_questions_error` maps `QuestionsError::Io` there.
TWO MORE, found by the begin_and_abort implementer — do not rediscover them either:
(c) `begin-cycle` has NO reachable state-based refusal on the pi-reviewed consume path. Verified: the FSM
table at `src/state.rs:167` defines `(PiReviewed, CycleStarted) => Active` unconditionally, and the call
site only runs when the state is already `PiReviewed`, so `can_transition` can never return `Err` there.
The branch is kept and typed as `Refused` because the `Result` must be handled, but it cannot fire. This
REINFORCES R03's finding that `begin-cycle`'s topic-state-eligibility gate does not exist — do not
document any state-based `E_REFUSED` for `begin-cycle` on this path.
(d) `begin_cycle.rs`'s `write_status` call now maps `StatusError` to `E_SCHEMA`/`E_IO` instead of
`E_INTERNAL` (an out-of-inventory fix). Check whether `begin-cycle`'s table needs those codes; note this
particular change is NOT covered by a dedicated test, so verify the behaviour live before documenting it.
TWO FURTHER GAPS, both found by the error-taxonomy verifier — do not rediscover them:
(a) `TopicsError::ThreadsRootMissing` now maps to `NotFound`/exit 4, but `umbod status`'s exit-code table
lists only 0 and 6. Add the `4 (E_NOTFOUND)` claim for a missing `__threads__/` root, and check every
other `enumerate_topics` consumer's table for the same omission.
(b) Exit 2 is genuinely AMBIGUOUS and this is PRE-EXISTING, not caused by the campaign: `E_SCHEMA` is 2,
and a clap usage error also exits 2 via clap's own `std::process::exit`, bypassing `format_error`
entirely. A script branching on 2 cannot tell "bad CLI usage" from "bad on-disk file". Say so plainly in
§3's Exit codes section rather than leaving each command's bullet to imply 2 means only one of them.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md` — an `E_SCHEMA` bullet on each command demonstrated to return it
**Consistency Checks**: `cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(cli): document the E_SCHEMA code for malformed STATUS frontmatter`

## Step 4: Close out the round-04 reports
**Goal**: Leave no report claiming an open finding that this campaign resolved.
**Implementation Logic**:
Update the frontmatter `status: open` in all three round-04 reports to reflect resolution, and rewrite
`__reports__/umbod-cli/README.md`'s Round 04 bullets and Status section to record what shipped in
v0.9.2, following the phrasing pattern the Round 02 and Round 03 entries already use.
Record the three corrected premises explicitly — the `find_topic` 9-vs-8 miscount, the `TopicsError`
scope, and the false `paths.rs` precedent — so a future reader knows the reports contained errors and
what they were. A resolution note that hides the corrections leaves the same trap for the next campaign.
Do NOT rewrite the reports' body findings. They are a dated record; the status and the README index are
what change.
COMMIT-TYPE NOTE: this project's vocabulary uses `report(<topic>)` for report-document commits (see
`cliff.toml`, where `report` is a recognised non-bumping type), but the managing-roadmaps leaf grammar
only admits the conventional-commit types, so the Commit field below reads `docs`. Use
`report(umbod-cli): close round 04 — exit-code campaign resolved in v0.9.2` for the ACTUAL commit. Both
types are non-bumping, so the v0.9.2 target is unaffected either way.
**Deliverables**: `__reports__/umbod-cli/04-*.md` — frontmatter status updated; `__reports__/umbod-cli/README.md` — Round 04 bullets and Status section recording the resolution and the three corrected premises
**Consistency Checks**: `bash /Users/hacker/.claude/skills/managing-roadmaps/scripts/dirtree-rdm.sh validate __roadmap__/umbod-v0-9-2-exit-codes/` (expected: PASS)
**Commit**: `docs(umbod-cli): close round 04 — exit-code campaign resolved in v0.9.2`

## Step 5: Prove every remaining claim is backed
**Goal**: Make "the doc is a truthful contract" a checked fact rather than an assertion.
**Implementation Logic**:
Walk every `**Exit codes**:` bullet left in `docs/cli.md` and classify each as backed by a named test, or
verified live in this step. Anything neither is a residual gap — either back it or delete it.
This is the campaign's central claim, so the check must be an enumeration and not a spot-check. Record
the count of claims and how each is backed in the Progress note.
Then rebuild release and run `regen_docs --check` one final time, since the earlier steps changed prose
that sits adjacent to generated example blocks.
**Deliverables**: none (verification only); Progress note enumerating every exit-code claim with its backing test or live verification
**Consistency Checks**: `cargo run --example regen_docs -- --check` (expected: PASS)
**Commit**: `docs(cli): verify every remaining exit-code claim is test-backed or live-verified`
