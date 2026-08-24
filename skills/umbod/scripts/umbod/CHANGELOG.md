# Changelog

All notable changes to the `umbod` skill are documented here.
Only commits that touch `skills/umbod/` (the crate source and skill docs) are included.

## [0.8.2] - 2026-08-24

### Refactor

- *(umbod-retired-glyphs)* Promote retired-glyph set to one const
## [0.8.1] - 2026-08-13

### Bug Fixes

- *(umbod-questions)* Thread ShowMode through the cards view
- *(umbod-reporting-seam)* Compose transition with details_human, not replace it
- *(umbod-reporting-seam)* Route answer/ask summaries through mutation_summary_parts
- *(umbod-questions)* Move Answer/Replace/Add/Revise/Clear preconditions into apply_mutation
- *(umbod-answer)* Drop handler-level nothing-to-replace parse now that apply_mutation owns it
- *(umbod-answer)* Cap render_summary's human-mode detail, opt-in per caller
- *(umbod-answer)* Widen mutation-summary detail cap to 100 as a call-site argument
- *(umbod-answer)* Raise mutation-summary cap 100 -> 120, name both bounds
- *(umbod-show)* Retire the last Unicode ellipsis emission site
- *(umbod-questions-id-hint)* Add matcher::padded_id_hint predicate
- *(umbod-questions-id-hint)* Surface the zero-pad hint in the empty banner

### Refactor

- *(umbod-reporting-seam)* Add mutation_summary_parts shared helper
- *(umbod-matcher)* Add canonicalize_q_id, the shared Q-ID canonicalization axis
- *(umbod-ux)* Promote truncate_cell to shared src/ux/text.rs
- *(umbod-inbox-ack)* Fold entry_preview's truncation into truncate_cell
## [0.8.0] - 2026-08-13

### Bug Fixes

- *(umbod-questions)* Prune obsolete write-mode tests, restore cargo test
- *(umbod-questions)* Stop injecting absent priority line on serialize
- *(umbod-fsm)* Dismissal is not an answer; collapse stall partition
- *(umbod-questions)* Zero-pad asked-cycle label in serialize_section
- *(umbod-answer)* AlreadyAnswered hint names --replace/--add, not retired flags
- *(umbod-ask)* Reject --hard with --withdraw, matching --priority
- *(umbod-ask)* Resolve mod matcher; collision after rebase

### Features

- *(umbod-matcher)* Add shared topic/id pattern matcher
- *(umbod-questions)* Add dismissed status, tombstone grammar, one signature composer
- *(umbod-questions)* Rebuild writer as serialize_section + apply_mutation
- *(umbod-fsm)* PI dismissal signal, show status field, strike-drift lint
- *(umbod-questions)* Read-only dashboard with combinable filters and --show
- *(umbod-answer)* Add answer verb with truthful transitions
- *(umbod-ask)* Shared grammar, revise/withdraw, HEAD inference

### Refactor

- *(umbod-gitops)* Add topic_slug_from_head, absorb validate inline copy
- *(umbod-questions)* Strip set_answer and the questions write branch
- *(umbod-questions)* Extract questions_view module
## [0.7.4] - 2026-08-03

### Bug Fixes

- *(umbod-onerule)* Name WORKLOG as the hand-authored exception to the no-hand-edit rule
## [0.7.3] - 2026-08-03

### Bug Fixes

- *(umbod-verifier)* Route the verdict block to WORKLOG, not HANDOFF
## [0.7.2] - 2026-07-29

### Bug Fixes

- *(umbod-ack)* Refresh the on-disk index so ack leaves the repository clean
- *(umbod-begin-cycle)* Stop sweeping unrelated staged content into protocol commits

### Refactor

- *(umbod-git-ops)* Add a scoped-commit primitive that keeps the on-disk index consistent
- *(umbod-scoped-commit)* Route init and inbox-ack through the shared primitive
## [0.7.1] - 2026-07-29

### Bug Fixes

- *(umbod-finish-cycle)* Re-align HEAD to the PI working branch after the merge-back
- *(umbod-finish-cycle)* Name the branch HEAD was left on in the realign warning
- *(umbod-finish-cycle)* Read topic STATUS before the merge-back realigns HEAD

### Refactor

- *(umbod-git-ops)* Make the safe-checkout primitive generic over the branch name
- *(umbod-finish-cycle)* Name the merge-back after the PI working branch
## [0.7.0] - 2026-07-24

### Bug Fixes

- *(umbod-finish-cycle)* Exempt the active cycle WORKLOG from the L3 clean-tree gate
- *(umbod-finish-cycle)* Scope pre-tag reclaim to synthesized files, preserve and log WORKLOG

### Features

- *(umbod-cycles)* Add WORKLOG template asset and render/unauthored helpers
- *(umbod-begin-cycle)* Write and commit a writable WORKLOG template on fresh cycles
- *(umbod-cli)* [**breaking**] Remove the finish-cycle --worklog flag
- *(umbod-finish-cycle)* Refuse an unauthored WORKLOG before writing any cycle files

### Refactor

- *(umbod-cycles)* Seal the in-place WORKLOG instead of copying from a source path
## [0.6.0] - 2026-07-22

### Bug Fixes

- *(umbod-show)* Derive blocked-ness from open hard questions
- *(umbod-questions)* Derive blocked-ness in digest and table

### Features

- *(umbod-status)* Surface orphan-cycle advisory; refresh CLI help

### Refactor

- *(umbod-selection)* Consolidate read-only eligibility predicate
- *(umbod-next)* Drive selection and trace from shared predicate
- *(umbod-wake)* Remove the wake command
- *(umbod-state)* Delete auto_flip engine and AutoFlipEvent
- *(umbod-state)* Drop dead FSM triggers and Blocked edges
## [0.5.4] - 2026-07-11

### Bug Fixes

- *(umbod-wake)* Commit auto-flip STATUS mutations durably
## [0.5.3] - 2026-07-10

### Refactor

- *(umbod-init-start-status)* Scaffold new topics in needs-pi-review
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
