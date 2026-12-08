# Adoption

## Context
Closes the campaign: proves the catalogue install, then removes the dangling local skill symlinks that the plugin replaces, and records what was verified versus written to specification.

## Goal
One installation of the umbod skills remains on the machine, and the campaign record is honest about what the gates could and could not check.

## Pre-conditions
- [ ] The Nest pull request is merged and `cracking-shells` resolves to Nest
- [ ] `~/.claude/skills/umbod` and `~/.claude/skills/umbod-setup` still exist as dangling symlinks

## Success Gates
- ✅ `claude plugin list` shows `umbod` installed from `cracking-shells`
- ✅ Neither dangling symlink exists, and nothing else under `~/.claude/skills` changed
- ✅ Every campaign node is `done` or `blocked`, and the campaign README's gates are applied
- ✅ The campaign Gotchas record which ecosystems were verified end to end and which were written to specification

## Status
```mermaid
graph TD
    install_and_uninstall[Install And Uninstall]:::blocked
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `install_and_uninstall.md` | 📄 Leaf Task | 🚫 Blocked |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
