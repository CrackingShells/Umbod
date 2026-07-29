# umbod_commit_scoped — reports

Reports for the `umbod-commit-scoped` campaign: consolidating the scratch-index commit pattern into `git_ops::commit_scoped` and fixing the phantom-dirty index left by `umbod ack`.

## Round 00

| Document | Type | Status |
|:---------|:-----|:-------|
| [00-test_definition_v0.md](00-test_definition_v0.md) | test-definition | **latest** — referenced as R01 by the campaign roadmap |

## Round 01

| Document | Type | Status |
|:---------|:-----|:-------|
| [01-notice_finish_cycle_scope_v0.md](01-notice_finish_cycle_scope_v0.md) | notice | **latest** — `deferred` by PI decision |
| [01-notice_checkout_gate_diagnostic_v0.md](01-notice_checkout_gate_diagnostic_v0.md) | notice | **latest** — `open` |

## Status

The test plan is fixed before implementation. Its central claim: the bug survived 923 passing tests because the suite asserts *that a commit landed*, never *that the repository is clean afterwards* — only 2 of 923 tests assert cleanliness. 13 of 15 matrix rows therefore strengthen existing tests rather than adding new ones.

Two defects were reproduced before any fix was written. The `ack` index staleness is the reported one. The second — `begin-cycle` sweeping unrelated pre-staged content into protocol commits — was found during the commit-site audit and is reachable only when HEAD is already on `topic/<slug>`, which is the normal steady-state worker flow. A third suspected site, `finish_cycle::commit_close_cycle`, proved **unreachable** behind the L3 gate and was deliberately left un-migrated; see the round-01 notice.

Expected later round:
- `01-findings_v0.md` — the executed falsifiability proof (revert / observe red / restore / green), with captured diagnostics

Related: [`__roadmap__/umbod-commit-scoped/`](../../__roadmap__/umbod-commit-scoped/).
