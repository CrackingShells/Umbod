# umbod-cli reports

Reports on the `umbod` CLI (crate at `skills/umbod/scripts/umbod/`).

## Documents by round

### Round 00
- [00-observation_v0.md](00-observation_v0.md) — `wake` auto-flip persists STATUS uncommitted; same defect class as the v0.5.2 begin-cycle Bug #1, deferred to its own cycle.

### Round 01
- [01-questions_read_filtering_v0.md](01-questions_read_filtering_v0.md) — **(latest)** `--topic`/`--id` are exact-match only, no read-side `--id`; `--open`/`--answered` don't reach the already-anticipated `StatusFilter::Both` "all statuses" case.
- [01-questions_write_crud_and_messaging_v0.md](01-questions_write_crud_and_messaging_v0.md) — **(latest)** no delete/remove capability for questions/answers (deliberately closed `AnswerMode`); completion message always prints the same `"open → answered"` string regardless of overwrite/append.
- [01-pi_branch_auto_checkout_v0.md](01-pi_branch_auto_checkout_v0.md) — **(latest)** PI-branch guard only refuses, never auto-recovers; `finish-cycle`'s merge-back never re-aligns HEAD to the PI branch, likely the actual daily-friction trigger.

## Status

- Deferred follow-up captured: `wake` uncommitted-flip fragility (round 00). Tracked additionally as a macOS reminder on the **Umbod** list. Not yet scheduled into a campaign.
- Round 01: three UX observations from a dedicated read-only CLI audit (questions read filtering, questions write CRUD/messaging, PI-branch checkout friction). None yet scheduled into a campaign.
