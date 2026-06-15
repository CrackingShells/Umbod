# Per-command sweep

## Context
<1-2 sentences: where this node fits in the parent campaign, what it depends on, what it produces>

## Goal
<One-line objective for this level>

## Pre-conditions
- [ ] <Measurable entry criteria>

## Success Gates
- ✅ <Measurable completion criteria>

## Status
```mermaid
graph TD
    show[show command]:::inprogress
    search-reports[search-reports command]:::planned
    log[log command]:::planned
    validate-repair[validate + repair commands]:::planned
    status[status command (off Styler)]:::planned
    questions[questions command (off Styler)]:::planned
    next[next command (off Styler)]:::planned
    diff[diff command]:::planned
    wake[wake command]:::planned
    mutating-summaries[13 mutating-command summaries]:::planned
    errors[error formatter]:::planned
    verification[Consistency + test verification]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `show.md` | 📄 Leaf Task | 🔄 In Progress |
| `search-reports.md` | 📄 Leaf Task | ⬜ Planned |
| `log.md` | 📄 Leaf Task | ⬜ Planned |
| `validate-repair.md` | 📄 Leaf Task | ⬜ Planned |
| `status.md` | 📄 Leaf Task | ⬜ Planned |
| `questions.md` | 📄 Leaf Task | ⬜ Planned |
| `next.md` | 📄 Leaf Task | ⬜ Planned |
| `diff.md` | 📄 Leaf Task | ⬜ Planned |
| `wake.md` | 📄 Leaf Task | ⬜ Planned |
| `mutating-summaries.md` | 📄 Leaf Task | ⬜ Planned |
| `errors.md` | 📄 Leaf Task | ⬜ Planned |
| `verification/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
