# Post-Foundations

## Context
Runs after the two Track-A foundation leaves (`provenance.md` A-1, `semver.md` A-3) are done. It holds `wkas doctor` (A-2), which consumes the provenance A-1 embedded, and everything downstream of doctor: the doctor tests (A-4) and the whole Track B skill subgraph. Nothing here can start until provenance and semver are complete.

## Reference Documents
- [R01 Approved plan §Track A](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — A-2 doctor check procedure + UX-conformance mandate; the sequencing of A-2 before Track B's A0/A7
- [R06 wkas-output-ux guidelines](../../../__canons__/wkas-output-ux/00-guidelines_v0.md) — the canon doctor must conform to (modes, colour, gutter)
- [R07 wkas-output-ux tokens](../../../__canons__/wkas-output-ux/00-tokens_v0.md) — the token vocabulary doctor's renderer reuses
- [R05 wkas CLI reference](../../../skills/working-async/scripts/wkas/docs/cli.md) — ubiquitous flags and the existing command surface doctor must read as part of

## Goal
Add the `wkas doctor` self-diagnosis surface (UX-canon-conformant) on top of the provenance foundation, then unblock its tests and the setup skill.

## Pre-conditions
- [ ] `provenance.md` (A-1) is done — `wkas --version` carries the source SHA, source dir, and dirty-flag
- [ ] `semver.md` (A-3) is done — version is no longer frozen

## Success Gates
- ✅ `wkas doctor` exists, exits 0 on a fresh build and non-zero with a STALE rebuild line after an un-rebuilt source commit [run]
- ✅ All children (`doctor.md`, `post-doctor/`) are done [static]

## Status
```mermaid
graph TD
    doctor[A-2 wkas doctor Subcommand]:::inprogress
    post-doctor[Post-Doctor]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `doctor.md` | 📄 Leaf Task | 🔄 In Progress |
| `post-doctor/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
