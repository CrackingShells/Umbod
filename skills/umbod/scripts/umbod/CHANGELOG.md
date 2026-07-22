# Changelog

All notable changes to the `umbod` skill are documented here.
Only commits that touch `skills/umbod/` (the crate source and skill docs) are included.

## [0.6.0] - 2026-07-22

### BREAKING CHANGES

- *(umbod-cli)* Remove `umbod wake`. Topic selection is now `umbod next` (read-only preview) → `umbod begin-cycle <topic>`, which performs the checkout and prints the manifest paths that `wake` used to emit. Reactivating a `needs-pi-review` topic now requires an explicit `umbod ack` — there is no more file-signal auto-reactivation. Blocked-ness is derived live from open hard questions at selection/render time (`umbod next`, `umbod show`, `umbod questions`) instead of being persisted as `state: blocked`. The orphan-cycle advisory `wake` used to print now appears in `umbod status`.

## [0.5.4] - 2026-07-11

### Bug Fixes

- *(umbod-wake)* Commit auto-flip STATUS mutations so they survive checkout
## [0.5.3] - 2026-07-10

### Changed

- *(umbod-init)* Scaffold new topics in `needs-pi-review` (was `active`) so they await a PI signal (`umbod ack` or an INTENT/INBOX edit) before `umbod next`/`wake` will surface them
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
