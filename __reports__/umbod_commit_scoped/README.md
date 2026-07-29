# umbod_commit_scoped — reports

Reports for the `umbod-commit-scoped` campaign: consolidating the scratch-index commit pattern into `git_ops::commit_scoped` and fixing the phantom-dirty index left by `umbod ack`.

## Round 00

| Document | Type | Status |
|:---------|:-----|:-------|
| [00-test_definition_v0.md](00-test_definition_v0.md) | test-definition | **latest** — referenced as R01 by the campaign roadmap |

## Status

The test plan is fixed before implementation. Its central claim: the bug survived 923 passing tests because the suite asserts *that a commit landed*, never *that the repository is clean afterwards* — only 2 of 923 tests assert cleanliness. 13 of 15 matrix rows therefore strengthen existing tests rather than adding new ones.

Expected later rounds:
- `01-findings_v0.md` — the executed falsifiability proof (revert / observe red / restore / green), with captured diagnostics
- `01-notice_finish_cycle_scope_v0.md` — proposal to migrate `finish_cycle::commit_close_cycle`, whose scope leak is currently unreachable behind the L3 gate
- `01-notice_checkout_gate_diagnostic_v0.md` — proposal to teach `checkout_branch`'s refusal to distinguish an index-only disagreement from a genuinely modified working tree

Related: [`__roadmap__/umbod-commit-scoped/`](../../__roadmap__/umbod-commit-scoped/).
