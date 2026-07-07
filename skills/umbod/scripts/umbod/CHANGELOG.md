# Changelog

All notable changes to the `umbod` skill are documented here.
Only commits that touch `skills/umbod/` (the crate source and skill docs) are included.

## [0.5.2] - 2026-07-07

### Bug Fixes

- *(umbod-begin-cycle)* Commit pi-reviewed→active flip so it survives checkout
- *(umbod-finish-cycle)* Validate transition before writing cycle files
- *(umbod-finish-cycle)* Auto-reclaim pre-tag orphans on retry
## [0.5.1] - 2026-07-03

### Refactor

- *(umbod-identity)* Make agent identity setup unskippable at cycle start
## [0.5.0] - 2026-07-03

### Bug Fixes

- *(umbod-table-cap)* Cap questions/log/status table columns by default

### Features

- *(umbod-table-cap)* Add opt-in max-column-width field to table model
- *(umbod-table-cap)* Truncate over-cap table cells with ASCII ellipsis
- *(umbod-wrap)* Add opt-in hard-wrap for HumanRenderer paragraphs
- *(umbod-questions-full)* Add --full cards reading view to questions
## [0.4.1] - 2026-06-28

### Refactor

- *(umbod-rename)* Rename working-async/wkas to umbod
