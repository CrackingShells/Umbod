# Distribution

## Context
Makes the published plugin reachable and proves the distribution path. Consumes the released plugin root on `main` and produces the Nest catalogue entries plus a verified install from `cracking-shells`.

## Goal
`umbod@cracking-shells` resolves from the org's single catalogue and installs as a user would install it.

## Pre-conditions
- [ ] Tag `v0.13.0` and its bump commit exist on the default branch of `CrackingShells/Umbod`
- [ ] `CrackingShells/Nest` is cloneable and still owns the `cracking-shells` marketplace name

## Success Gates
- ✅ Both Nest catalogues list `umbod` in the same position, with no version pin
- ✅ Nest's `claude plugin validate .` passes and its README has the row
- ✅ The Nest pull request is open and handed to the PI
- ✅ `claude plugin install umbod@cracking-shells` succeeds and both skills resolve

## Status
```mermaid
graph TD
    nest_listing[Nest Listing]:::planned
    adoption[Adoption]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `nest_listing.md` | 📄 Leaf Task | ⬜ Planned |
| `adoption/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
