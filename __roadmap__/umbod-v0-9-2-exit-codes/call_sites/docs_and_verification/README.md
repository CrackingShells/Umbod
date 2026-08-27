# Docs And Verification

## Context
Depth-2 level, and the campaign's last work before release. Runs only after every call-site leaf has
merged, because the doc corrections describe final behavior and the boundary e2e script asserts it.
Two independent leaves: one corrects `docs/cli.md`'s prose to match reality (including the new
`E_SCHEMA` claims the exhaustive `StatusError` mapping creates), the other proves the contract at the
real process boundary rather than through in-process error downcasts. Produces the content the
`main`-side version bump then ships.

## Reference Documents
- [R03 docs accuracy notice](../../../../__reports__/umbod-cli/04-docs_exit_code_accuracy_notice_v0.md) — the 13 mismatched claims, grouped by why each is wrong
- [R05 release runbook](../../../../skills/umbod/scripts/umbod/docs/release.md) — why `regen_docs --check` is a release gate and what it does not cover

## Goal
Make `docs/cli.md` a truthful contract again and prove the corrected exit codes fire at the real process boundary.

## Pre-conditions
- [ ] All seven `call_sites/` leaves `done` and merged
- [ ] Level-1 integration checkpoint passed: exhaustive `anyhow!` sweep diffed against R01's inventory
- [ ] The exhaustive `StatusError` mapping is confirmed live, so the set of new `E_SCHEMA` commands is known rather than predicted

## Success Gates
- ⬜ All 13 R03 claims are corrected in prose; none is left describing a removed feature or an impossible race
- ⬜ Every command whose malformed-file path now returns `E_SCHEMA` documents `2 (E_SCHEMA)`
- ⬜ `cargo run --example regen_docs -- --check` passes against a freshly built release binary
- ⬜ `bash tests/e2e/08_exit_codes.sh target/release/umbod` asserts real `$?` values for 4, 7, 8 and 2
- ⬜ The three round-04 reports are no longer `status: open`, and `__reports__/umbod-cli/README.md`'s Round 04 lines record the resolution

## Gotchas
**`docs_exit_code_accuracy` IS AUTHORED BY THE COORDINATOR, SO ITS VERIFIER IS MANDATORY.** The rule against verifying one's own dispatches applies to the coordinator's own hands-on work too. This is the one leaf where the verifier is not a risk judgement but a structural requirement.
**EXIT-CODE PROSE IS HAND-WRITTEN; ONLY `**Examples**:` BLOCKS ARE GENERATED.** `examples/regen_docs.rs` rewrites nothing but the indented capture blocks. Edit the `**Exit codes**:` bullet lists directly. Run `--check` anyway, because typed errors change the stderr text that some examples capture.
**THE FOUR PHANTOM CLAIMS ARE CORRECTED, NOT BUILT.** `init`'s reserved-slug check, `begin-cycle`'s hard-question hard-block, `begin-cycle`'s state-eligibility gate and `finish-cycle`'s `E_CONCURRENT` drift detection are all deleted from the prose. Building any of them would be a `feat` commit, which git-cliff bumps to minor and breaks the v0.9.2 target; `finish-cycle`'s drift detection was also removed deliberately, per that module's own doc comment.
**A VACUOUSLY-PASSING E2E SCRIPT IS A SILENT FAILURE.** `tests/e2e/lib.sh` exists because in-process tests could not see two real defects. A script that exits 0 without ever having asserted a non-zero `$?` is worse than no script; the verifier's job is to try to make it pass while broken.

## Status
```mermaid
graph TD
    docs_exit_code_accuracy[Docs Exit Code Accuracy]:::done
    e2e_exit_code_boundary[E2E Exit Code Boundary]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `docs_exit_code_accuracy.md` | 📄 Leaf Task | ✅ Done |
| `e2e_exit_code_boundary.md` | 📄 Leaf Task | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `e2e_exit_code_boundary.md` | --- | 2 | branch claude/v092-e2e. 15 assertions at the real process boundary; teeth proven by a committed-then-reverted inversion. Coordinator hardened the ambiguous exit-2 assertion to pin the stable code. |
| `docs_exit_code_accuracy.md` | --- | 6 | coordinator-authored, MANDATORY verifier. All 13 R03 claims corrected plus a 14th in prose and 2 defects in section 3. Verifier found the census's 0-unaccounted claim was FALSE (substring-per-file heuristic); 5 missing tests then written, all teeth-checked. |
