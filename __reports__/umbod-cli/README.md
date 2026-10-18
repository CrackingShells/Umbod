# umbod-cli reports

Reports on the `umbod` CLI (crate at `skills/umbod/scripts/umbod/`).

## Documents by round

### Round 00
- [00-observation_v0.md](00-observation_v0.md) — `wake` auto-flip persists STATUS uncommitted; same defect class as the v0.5.2 begin-cycle Bug #1, deferred to its own cycle.

### Round 01
- [01-questions_read_filtering_v0.md](01-questions_read_filtering_v0.md) — **(latest)** `--topic`/`--id` are exact-match only, no read-side `--id`; `--open`/`--answered` don't reach the already-anticipated `StatusFilter::Both` "all statuses" case.
- [01-questions_write_crud_and_messaging_v0.md](01-questions_write_crud_and_messaging_v0.md) — **(latest)** no delete/remove capability for questions/answers (deliberately closed `AnswerMode`); completion message always prints the same `"open → answered"` string regardless of overwrite/append.
- [01-pi_branch_auto_checkout_v0.md](01-pi_branch_auto_checkout_v0.md) — **(latest)** PI-branch guard only refuses, never auto-recovers; `finish-cycle`'s merge-back never re-aligns HEAD to the PI branch, likely the actual daily-friction trigger.

### Round 02
- [02-docs_cli_example_output_drift_v0.md](02-docs_cli_example_output_drift_v0.md) — `docs/cli.md` prints the retired `✓` glyph in 10 examples the renderer cannot produce (canon retires it; two test suites assert its absence); several state-change examples also omit the `<verb> topic <slug>:` prefix. **Resolved round 03.**

### Round 03
- [03-reopen_refused_code_and_canon_path_v0.md](03-reopen_refused_code_and_canon_path_v0.md) — two contract-vs-reality gaps found while regenerating the examples: `reopen`'s missing-`--confirm` refusal exits `15`/`E_INTERNAL` but its Exit-codes table documents `7`/`E_REFUSED` (`reopen.rs:62`, bare `anyhow!`); and a stale `umbod-output-ux/` canon path in `human.rs:6` (should be `wkas-output-ux/`). **Resolved by the v0.9.1 patch campaign.**

### Round 04
- [04-untyped_error_exit_codes_observation_v0.md](04-untyped_error_exit_codes_observation_v0.md) — **(latest)** 36 more call sites share the exact bug shape round 03 fixed two instances of: a bare `anyhow!`/raw error with no `UmbodError` in the chain, so the documented `E_REFUSED`/`E_NOTFOUND`/`E_ARGUMENT` never fires and the CLI silently returns `E_INTERNAL` instead. Full file:line inventory, grouped by target variant.
- [04-shared_find_topic_helper_notice_v0.md](04-shared_find_topic_helper_notice_v0.md) — **(latest)** 9 of the 36 sites are one lookup pattern copy-pasted per command module; notice on consolidating into one shared helper before patching all 9.
- [04-docs_exit_code_accuracy_notice_v0.md](04-docs_exit_code_accuracy_notice_v0.md) — **(latest)** 13 separate `docs/cli.md` claims that don't match real behavior for reasons other than the untyped-error bug — removed/never-built features, by-design no-ops documented as refusals, clap-level validation mismatches, and two architecturally-impossible race claims.

### Round 05
- [05-repair_confirm_reports_unapplied_fix_v0.md](05-repair_confirm_reports_unapplied_fix_v0.md) — **Superseded by round 07** (the command is being removed). `umbod repair --confirm` on a `STATUS.md` with no frontmatter reports `fixed: status-frontmatter-schema` and exits 0 while leaving the file byte-for-byte unchanged. A write path reporting success without writing; found during v0.9.2 verification and deliberately kept out of that release.

### Round 06
- [06-discover_parallel_walk_findings_v0.md](06-discover_parallel_walk_findings_v0.md) — **(latest)** the v0.10.0 parallel `discover --recursive` walk is 3.2x faster than v0.9.2 on `~/Documents` (1.54 s vs 4.98 s median, warm cache, default `-j 4`) with a byte-identical candidate set; `-j 8` is 15% faster still at +50% system CPU, `-j 16` regresses, and `-j 1` is 17% slower than the old sequential walk. Decision requested: keep the default at 4.

### Round 07
- [07-repair_retirement_and_state_damage_findings_v0.md](07-repair_retirement_and_state_damage_findings_v0.md) — **(latest)** four-angle audit of `repair` (history, damage model, code audit, ~35 injected faults): `repair` was the right tool in 0 cases; its STATUS fixer was dead from birth; its INTENT placeholder destroys a non-UTF-8 brief. The real damage is in git state, where umbod's own recovery advice deletes finalized cycles in a tagless clone. Repro corpus in [07-repro/](07-repro/).
- [07-aggregate_invalid_rows_notice_v0.md](07-aggregate_invalid_rows_notice_v0.md) — **(latest)** deferred to v0.12.0: `status`/`questions`/`list` should render a broken topic as an `invalid` row instead of failing as a whole.

### Round 08
- [08-v0_11_0_no_repair_knowledge_transfer_v0.md](08-v0_11_0_no_repair_knowledge_transfer_v0.md) — **(latest)** retrospective of the v0.11.0 campaign: what shipped, the four verifier rounds and what they caught (including a campaign-introduced case-insensitive-FS regression), where the PI's corrections were load-bearing, and the open questions carried to v0.12.0.

## Status

- Deferred follow-up captured: `wake` uncommitted-flip fragility (round 00). Tracked additionally as a macOS reminder on the **Umbod** list. Not yet scheduled into a campaign. **Superseded in part**: v0.8.1 corrected the stale `wake`/persisted-`blocked` *doc comments* in `questions.rs`/`state.rs`; the round-00 observation's underlying concern predates the wake retirement and is otherwise moot.
- Round 01: three UX observations from a dedicated read-only CLI audit (questions read filtering, questions write CRUD/messaging, PI-branch checkout friction). **All three were addressed by the v0.8.0 questions-CRUD campaign** (pattern filters + `--status`, the `answer`/`ask` CRUD verbs, truthful transitions).
- Round 02: one notice, doc-only. **Resolved 2026-08-25**: `docs/cli.md`'s example blocks are now generated from the real binary by `examples/regen_docs.rs` (never hand-typed), a `help_smoke` guard asserts no retired glyph + the `▏` gutter on every mutating example, and `docs/release.md` runs `regen_docs --check` as a release gate. Retired glyph count in the doc is now 0.
- Round 03: one observation, two confirmed defects (`reopen` refusal exit-code; stale canon path). **Resolved 2026-08-26** by the v0.9.1 patch campaign (`__roadmap__/umbod-v0-9-1-patch/`), which also surfaced the far larger round-04 finding while investigating this one.
- Round 04: one observation (36-site untyped-error inventory) + two notices (shared `find_topic` helper; 13 doc-accuracy gaps). **All three resolved 2026-08-27** by the v0.9.2 campaign (`__roadmap__/umbod-v0-9-2-exit-codes/`): 13 leaves across 3 levels, taking the bare-`anyhow!` count in `src/` from 42 to 12 (every survivor individually justified as legitimately `Internal`), consolidating four competing error-mapping idioms into `From` impls in `src/ux/error.rs`, collapsing a 9-way duplicated branch guard and an 8-way duplicated topic lookup, and adding `tests/e2e/08_exit_codes.sh` — the first test in the suite to assert exit codes at the real **process boundary** rather than an in-process error type.
  **The round-04 observation was itself wrong in both directions**, and the correction is appended to it: it counted 4 sites that cannot fire (two FSM refusals gated on unconditional edges; two `finish_cycle` reads that `enumerate_topics` always parses first), missed 3 real ones (`begin_cycle`'s `write_status`, `inbox_ack`'s no-workdir guard, `show`'s `parse_questions`), and scoped the `TopicsError` gap to `umbod status` when all 14 `enumerate_topics` callers were affected. Read the corrections section before treating that inventory as a checklist.
  Two findings beyond R03's 13 were also fixed: `docs/cli.md` §3's exit-3 cause described an INBOX/QUESTIONS race that a blocking `flock` makes impossible, and its exit-5 row presented a live cause for a code nothing in the crate constructs.
- Round 06: one findings report measuring the v0.10.0 campaign's (`__roadmap__/umbod-v0-10-0-list-discover/`) parallel walk. `decision-required: confirm` on keeping the `min(4, CPUs)` default.
- Round 07: one findings report + one notice. Drives the v0.11.0 campaign (`__roadmap__/umbod-v0-11-0-no-repair/`): delete `umbod repair` and `validate --fix`, no message may suggest umbod repairs state, and fix the destructive cycle-recovery paths. Supersedes round 05.
- Round 08: campaign closed; rounds 05 and 07 resolved by v0.11.0 except the aggregate-rows notice (deferred to v0.12.0).
