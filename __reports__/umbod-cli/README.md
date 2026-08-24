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
- [03-reopen_refused_code_and_canon_path_v0.md](03-reopen_refused_code_and_canon_path_v0.md) — **(latest)** two contract-vs-reality gaps found while regenerating the examples: `reopen`'s missing-`--confirm` refusal exits `15`/`E_INTERNAL` but its Exit-codes table documents `7`/`E_REFUSED` (`reopen.rs:62`, bare `anyhow!`); and a stale `umbod-output-ux/` canon path in `human.rs:6` (should be `wkas-output-ux/`).

## Status

- Deferred follow-up captured: `wake` uncommitted-flip fragility (round 00). Tracked additionally as a macOS reminder on the **Umbod** list. Not yet scheduled into a campaign. **Superseded in part**: v0.8.1 corrected the stale `wake`/persisted-`blocked` *doc comments* in `questions.rs`/`state.rs`; the round-00 observation's underlying concern predates the wake retirement and is otherwise moot.
- Round 01: three UX observations from a dedicated read-only CLI audit (questions read filtering, questions write CRUD/messaging, PI-branch checkout friction). **All three were addressed by the v0.8.0 questions-CRUD campaign** (pattern filters + `--status`, the `answer`/`ask` CRUD verbs, truthful transitions).
- Round 02: one notice, doc-only. **Resolved 2026-08-25**: `docs/cli.md`'s example blocks are now generated from the real binary by `examples/regen_docs.rs` (never hand-typed), a `help_smoke` guard asserts no retired glyph + the `▏` gutter on every mutating example, and `docs/release.md` runs `regen_docs --check` as a release gate. Retired glyph count in the doc is now 0.
- Round 03: one observation, two confirmed defects (`reopen` refusal exit-code; stale canon path), `status: open`, `urgency: low`. Both out of scope of the round-02 doc-regen fix. Tracked as a macOS reminder on the **Umbod** list.
