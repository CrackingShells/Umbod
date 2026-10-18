# umbod `repair` retirement and state-damage audit — Findings (v0)

Date: 2026-10-18

---
type: findings
topic: umbod-cli
date: 2026-10-18
version: v0
prior-version: none
key-metric: repair runs that left the project better than `git checkout`: 0 of ~35 fault variants (prior: N/A, delta: N/A)
decision-required: none
---

Decisions already taken with the PI on 2026-10-18 (recorded here so the campaign can cite them):
delete `umbod repair` and `umbod validate --fix/--confirm`; no message anywhere may suggest umbod can
repair state — fault messages describe the fault plus exact git facts only; `finish-cycle` re-run
completes its own interrupted transaction; `finish-cycle` refuses when the PI branch is checked out in
another worktree; one campaign, v0.11.0 (`__roadmap__/umbod-v0-11-0-no-repair/`).

## Headline Result

metric: fault variants where `repair` was the right tool
value: 0
unit: of ~35 injected variants (v0.10.0, `ee798af`)
prior: N/A
direction: new

## Results Tables

### What `repair` did across the injected faults

| Outcome | Variants | Examples |
|---|---|---|
| False success (prints "fixed", exit 0, file unchanged) | ~13 | STATUS: no fence, missing `state`, `state: banana`, unclosed fence, tab indent, duplicate key, STATUS.md deleted, topic dir deleted |
| Crash `E_INTERNAL`/15 after a dry run promised a fix | 4 | `stall_threshold: 0` (the docs' own example), `priority: bogus`, bad `review_cadence`, bad `proposed_resolution` |
| Wrote something | 3 | INTENT placeholder (masks the loss; **destroys a non-UTF-8 brief**), header-only INBOX/QUESTIONS (drops history) |
| No-op "ok: repaired (0 action(s))" | rest | every cycle/git fault: hash drift, orphan, tag, branch, snapshot ref, structure |

### Damage that actually occurs, and its status at v0.10.0

| Scenario | Reproduced by | Mechanically derivable from git? | v0.10.0 behaviour |
|---|---|---|---|
| Finalized cycle in a tagless clone | coordinator | yes (close commit + tree) | `status` says "unsealed"; `--abort-prior` deletes HANDOFF/ARTIFACTS and commits a blank WORKLOG over the sealed one |
| `pause`/`priority` with an unrelated staged file | coordinator | n/a (prevention) | staged file swept into the state-change commit |
| One topic's STATUS.md broken | coordinator | n/a | every enumerating command fails for every topic |
| `begin-cycle` from `needs-pi-review` / with open hard Q | coordinator (state) + code read (hard Q) | n/a | opens the cycle; docs promise a refusal |
| Non-UTF-8 INTENT.md + `repair --confirm` | coordinator | n/a | brief overwritten by placeholder |
| finish-cycle fails between close commit and tag | fault agent | yes (close commit) | re-run deletes committed files then refuses forever |
| Sealed cycle dir deleted, next cycle | fault agent | yes (tag tree) | `finish-cycle` prints success, makes no close commit |
| begin-cycle sync with uncommitted tracked edits | damage agent | n/a | force checkout discards the edits |
| inbox-ack crash between truncate and write | code read | no | unacked PI entries lost |
| finish-cycle retried after a mid-transaction failure | fault + damage agents | n/a | stall counter incremented twice |
| Worker in a linked worktree finishes a cycle | damage agent | yes | `main` moved under the PI checkout; next PI commit reverts the cycle |
| Clone without `refs/umbod/*` | code read | yes | every tagged cycle flagged as hash drift; pre-commit hook blocks |
| Concurrent `ask` | **not reproduced** (102 parallel asks, no loss) | — | no lock in code; race theoretical |

## Observations

| Signal | Baseline / Expected | Observed [source] | Interpretation |
|---|---|---|---|
| repair STATUS arm | fixes missing optional fields | serde defaults since `a327bcf` make that shape valid; all other shapes skipped [`state.rs:253-261`, `validate.rs:1205`] | dead from birth |
| repair reporting | report what was applied | `let _ = fix_violations(..)` discards skips [`repair.rs:340`] | false success by construction |
| INTENT placeholder | unblock `next`/`begin-cycle` | `next` selects a topic with no INTENT.md [verify/v.sh] | premise false; only silences `validate` and the hook |
| repair policy evolution | updated as features landed | 13 commits, only no-op arms + a branch gate [`git log --follow repair.rs`] | design never revisited |
| pointers to repair | point at fixable cases | `answer` hint names `validate <topic>` (invalid) then `repair` (skips that code) [`shared/mod.rs:80`] | misleading |
| recovery advice in tagless clone | safe | recommends `--abort-prior` on a finalized cycle [`status.rs:379`] | umbod's own advice destroys data |

## Charts & Visualizations

```
repair outcome over ~35 injected faults (v0.10.0)

no-op "repaired (0 actions)" | ███████████████  ~15
false success "fixed"        | █████████████    ~13
crash E_INTERNAL/15          | ████              4
wrote something (harmful/    | ███               3
  inferior to git)           |
correct and useful           |                   0
```
Caption: counts are per fault variant, not per run; "~" where the agents' variant grouping overlaps.

```mermaid
flowchart LR
  A[tagless clone] --> B["status: 'unsealed cycle'"]
  B --> C["begin-cycle --abort-prior"]
  C --> D[HANDOFF/ARTIFACTS deleted]
  C --> E[blank WORKLOG committed over sealed one]
```
Caption: the reproduced data-loss chain; every step is umbod's own guidance.

## Contradictions & Surprises

- The fixer's documented purpose was unreachable on the day it was written.
- The worst damage is caused by umbod's recovery advice, not by the faults themselves.
- `doctor` checks binary staleness only; it returned 0 in every fault scenario.
- One agent claim (concurrent `ask` loses questions) did not reproduce.

## Steering Questions

- [now] Approved: campaign `umbod-v0-11-0-no-repair` (8 leaves, 2 levels).
- [next run] Aggregate `invalid` rows for `status`/`questions`/`list` deferred to v0.12.0 (see the round-07 notice).
- [later] Should `ask`/`answer` take a lock even though the race did not reproduce?

## Pointers

- Repro corpus: [07-repro/](07-repro/) (`UMBOD_BIN=<binary> bash <script>`)
- Superseded observation: [05-repair_confirm_reports_unapplied_fix_v0.md](05-repair_confirm_reports_unapplied_fix_v0.md)
- Deferred work: [07-aggregate_invalid_rows_notice_v0.md](07-aggregate_invalid_rows_notice_v0.md)
- Campaign: [`__roadmap__/umbod-v0-11-0-no-repair/`](../../__roadmap__/umbod-v0-11-0-no-repair/)
