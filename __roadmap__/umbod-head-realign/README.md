# umbod-head-realign

## Context
`umbod finish-cycle` merges `topic/<slug>` into the PI working branch but leaves HEAD on the topic branch — `merge_no_ff` only refreshes HEAD when it is already on the target (`src/git_ops.rs:834-836`, "the caller is responsible for re-aligning") and its caller `merge_back_to_main_or_refuse` never discharges that responsibility. So every closed cycle silently advances the PI branch ref while the checkout stays behind, and the next PI-side command trips `assert_head_on_working_branch`. This campaign makes finish-cycle hand the checkout back on the PI branch. Consumes the observation report at `__reports__/umbod-cli/01-pi_branch_auto_checkout_v0.md`; depends on nothing external.

## Reference Documents
- [R01 observation](../../__reports__/umbod-cli/01-pi_branch_auto_checkout_v0.md) — mechanism trace, location map, and the hand-off questions this campaign answers

## Goal
After a successful merge-back, `finish-cycle` leaves HEAD on the configured PI working branch (`umbod.pi.branch`, default `main`), warning and continuing rather than failing when the checkout is blocked.

## Pre-conditions
- [ ] Plan approved (`~/.claude/plans/this-session-will-introduce-resilient-hollerith.md`)
- [ ] Observation report R01 present under `__reports__/umbod-cli/`
- [ ] Working tree clean on the integration branch `claude/macos-reminder-pi-branch-checkout-9ffbe6`

## Success Gates
- ⬜ After `umbod finish-cycle` succeeds, `git rev-parse --abbrev-ref HEAD` reports the PI working branch — for the default `main` and for a configured `umbod.pi.branch`
- ⬜ A gated PI command run immediately after `finish-cycle` succeeds with no intervening `git checkout`
- ⬜ A blocked realignment warns on stderr and still exits 0, with the close commit, tag, and merge all landed
- ⬜ `cargo build && cargo clippy --all-targets && cargo test` clean, `begin-cycle`'s refusal wording unchanged
- ⬜ No passage in `docs/cli.md`, `references/cycle-protocol.md`, or `references/git-discipline.md` still asserts that finish-cycle leaves the checkout on the topic branch
- ⬜ `git cliff --bumped-version --include-path "skills/umbod/**"` → `v0.7.1`

## Status
```mermaid
graph TD
    checkout_helper[Branch-generic checkout primitive]:::planned
    realign[HEAD realignment in finish-cycle]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `checkout_helper.md` | 📄 Leaf Task | ⬜ Planned |
| `realign/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
