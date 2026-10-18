# Cycle Seal Guards

**Goal**: Classify a cycle as finalized without relying on tags, and make every destructive path (abort-cycle, `--abort-prior`, finish-cycle's pre-tag reclaim) refuse to touch a finalized cycle, with fact-only advisories.
**Pre-conditions**:
- [ ] Task branch cut from the integration tip after the coordinator pre-step; baseline `cargo test --no-fail-fast` green in the task worktree
- [ ] Campaign README Gotchas read in full — `cycle_seal` semantics and the messaging rule are locked
**Success Gates**:
- ⬜ `cargo test --test seal_guards` passes; every test in it was red before Step 2/3 (non-vacuity shown by reverting the guard)
- ⬜ In a `git clone --no-tags` of a project with one finished cycle: `umbod status` prints no "unsealed"/"--resume"/"--abort-prior"; `begin-cycle` opens cycle n+1; `abort-cycle` exits 7; cycle-000's three files are byte-identical before and after (pinned in `tests/seal_guards.rs`)
- ⬜ `! git grep -nE "recover with|pass --resume|--abort-prior to discard|Crash-recovery|crash recovery" -- src` (from the crate dir)
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED`; clippy no new warning; `regen_docs -- --check` passes
**References**: [R01 Damage table](../../__reports__/umbod-cli/07-repair_retirement_and_state_damage_findings_v0.md) — the tagless-clone chain; [R02 verify/v.sh](../../__reports__/umbod-cli/07-repro/verify/v.sh) — scenario A; `src/cycles.rs:357` `detect_orphan_cycle`; `src/commands/llm/finish_cycle.rs:576` `reclaim_pre_tag_orphan`, `:654` `read_head_blob`

## Step 1: Write the failing seal-guard suite
**Goal**: Pin the destructive behaviours and the classification edge cases before changing them.
**Implementation Logic**:
New file `tests/seal_guards.rs` (in-process via the library handlers, reusing `tests/common` and a local scaffold helper copied from `tests/cmd_finish_cycle.rs` per the file-local convention). Build a real finished cycle (init, ack, checkout topic, begin-cycle, author WORKLOG, finish-cycle, back on main), then delete the tag `cycle/<slug>/000` to model a tagless clone. Assert:
1. `status` output contains no `unsealed`, `--resume`, `--abort-prior`; it contains the close commit's short OID and the missing tag name;
2. `begin-cycle` (after `ack`) opens `cycle-001`; cycle-000's WORKLOG/HANDOFF/ARTIFACTS bytes unchanged;
3. `abort-cycle` returns `E_REFUSED` and leaves the dir byte-identical; `begin-cycle --abort-prior` leaves it byte-identical;
4. CommittedUnsealed: HANDOFF.md + ARTIFACTS.md committed by hand with no close commit → `abort-cycle` refuses with a fact-only message;
5. a genuinely open cycle (WORKLOG only, uncommitted) is still classified Open (`detect_orphan_cycle` returns it);
6. unborn HEAD with uncommitted sealed files (`cmd_dashboard.rs` `finalize_cycle_without_tag` shape) is Open, no panic;
7. the project reached through a symlinked path classifies identically (canonicalization);
8. finish-cycle re-run on a finalized-untagged cycle never unlinks HANDOFF/ARTIFACTS (files still present; it may still fail — completion is level 2).
**Deliverables**: `tests/seal_guards.rs` — tests `seal_tagless_clone_status_states_facts_only`, `seal_tagless_clone_begin_opens_next_cycle`, `seal_abort_refuses_finalized_untagged`, `seal_abort_prior_leaves_finalized_untouched`, `seal_committed_unsealed_is_refused`, `seal_open_cycle_still_orphan`, `seal_unborn_head_is_open`, `seal_symlinked_project_path`, `seal_reclaim_never_unlinks_tracked_files`
**Consistency Checks**: `cargo test --test seal_guards` (expected: FAIL)
**Commit**: `test(cycles): pin tag-independent seal classification and guards`

## Step 2: Add the tag-independent seal predicate
**Goal**: One predicate every caller uses to tell Open from finalized.
**Implementation Logic**:
In `src/cycles.rs`: `pub enum CycleSeal { Open, Finalized { tagged: bool, close_commit: Option<Oid> }, CommittedUnsealed }` and `pub fn cycle_seal(topic: &Topic, repo: &Repository, n: u32) -> CyclesResult<CycleSeal>` per the Gotchas definition; helpers `fn cycle_rel_path(topic, repo, n, file) -> Option<String>` using `fs::canonicalize` on both `topic.root` and `repo.workdir()` (None when not under the workdir), `pub fn find_close_commit(repo, slug, n) -> Option<Oid>` (revwalk from HEAD, all parents, exact summary from `commits::format_message(CommitType::Chore, slug, "close cycle-NNN")`, and the commit's tree must contain the cycle's HANDOFF.md). Move `read_head_blob` from `finish_cycle.rs` to `cycles.rs` as `pub(crate)`, returning `Ok(None)` on unborn HEAD. `detect_orphan_cycle` returns `Some(n)` only when the latest cycle is `Open`. Add `pub fn detect_untagged_finalized_cycle(topic, repo) -> CyclesResult<Option<(u32, Option<Oid>)>>`. Update the `cycles.rs:17-19,333-352` docs.
**Deliverables**: `src/cycles.rs` — `CycleSeal`, `cycle_seal`, `cycle_rel_path`, `find_close_commit`, `read_head_blob`, `detect_untagged_finalized_cycle`, Open-only `detect_orphan_cycle`; `src/commands/llm/finish_cycle.rs` — uses `cycles::read_head_blob`
**Consistency Checks**: `cargo test --test seal_guards -- seal_open_cycle_still_orphan seal_unborn_head_is_open seal_symlinked_project_path` (expected: PASS); `cargo test --test cycle_lifecycle` (expected: PASS)
**Commit**: `fix(cycles): classify finalized cycles without relying on tags`

## Step 3: Guard every destructive path and state facts only
**Goal**: No command deletes or reopens a finalized cycle; advisories describe facts.
**Implementation Logic**:
1. `abort_cycle.rs:84-94`: refuse (`UmbodError::Refused`, exit 7) when `cycle_seal` is `Finalized` or `CommittedUnsealed`; text names the cycle, the close commit OID (or "no close commit"), the tag name and whether it exists — no command.
2. `begin_cycle.rs:443` `abort_orphan_dir`: defensive `cycle_seal` check returning `Refused` for non-Open.
3. `finish_cycle.rs:576-622` `reclaim_pre_tag_orphan`: never unlink a `FINISH_SYNTHESIZED_FILES` path whose blob is in HEAD's tree (use `read_head_blob`).
4. `pi/status.rs:374-386` `build_orphan_advisories`: Open → `"{slug} cycle-{n:03} is open: no close commit and no tag cycle/{slug}/{n:03}"`; finalized-untagged → `"{slug} cycle-{n:03} is finalized at {short_oid} but tag cycle/{slug}/{n:03} is absent; tags are not pushed by default"`. `begin_cycle.rs:243-244` orphan refusal: same Open fact text, no flags named. Update `status.rs:103-109,365-373`, `begin_cycle.rs:9-12`, `abort_cycle.rs:7-12` docs.
5. Update pinned tests that assert the old wording: `tests/cmd_begin_cycle.rs:154,1186-1187`, `tests/cmd_dashboard.rs:513-517,539` (replace the now-vacuous `!contains("unsealed cycle")` with a positive assertion on the new phrase), the abort-cycle refusal tests.
**Deliverables**: `src/commands/llm/abort_cycle.rs` — seal-based refusal; `src/commands/llm/begin_cycle.rs` — `abort_orphan_dir` guard, fact-only orphan refusal; `src/commands/llm/finish_cycle.rs` — tracked-file-safe `reclaim_pre_tag_orphan`; `src/commands/pi/status.rs` — fact-only `build_orphan_advisories`
**Consistency Checks**: `cargo test --test seal_guards` (expected: PASS); `cargo test --no-fail-fast 2>&1 | tee test.log; ! grep -q "test result: FAILED" test.log` (expected: PASS)
**Commit**: `fix(cycles): refuse destructive recovery on finalized cycles`

## Step 4: Help text and docs
**Goal**: Flags and docs describe what they do, without recovery language, and match the code.
**Implementation Logic**:
`src/cli.rs:560,562,587,595-596`: describe `--resume` ("continue writing into the open cycle directory"), `--abort-prior` ("delete the open cycle directory before starting; refused for finalized cycles"), `--no-tag`, and abort-cycle's about without "crash recovery". `docs/cli.md` `:282`, status `:523-527`, begin-cycle `:1460-1483` (incl. `--resume`/`--abort-prior` are no-ops when no Open cycle exists), abort-cycle `:1620-1632` (fix the false "removes the snapshot ref" claim — `abort_cycle.rs` only removes the directory), `skills/umbod/references/umbod-patterns.md:265-281` (same claim, finalized-cycle refusal). Regenerate with `regen_docs -- --write`.
**Deliverables**: `src/cli.rs` — reworded help for `--resume`, `--abort-prior`, `--no-tag`, `abort-cycle`; `docs/cli.md` regions above; `skills/umbod/references/umbod-patterns.md` §6
**Consistency Checks**: `cargo build --release && cargo run --example regen_docs -- --check` (expected: PASS); `! git grep -nE "recover with|Crash-recovery|crash recovery|snapshot ref deleted" -- src docs ../../references` (expected: PASS)
**Commit**: `docs(cycles): describe finalized-cycle refusals as facts`
