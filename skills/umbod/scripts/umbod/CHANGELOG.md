# Changelog

All notable changes to the `umbod` skill are documented here.
Only commits that touch `skills/umbod/` (the crate source and skill docs) are included.

## [0.12.0] - 2026-12-01

### Bug Fixes

- *(project)* Paint the show-mode name by its topic state

### Features

- *(list)* Color project names by their most urgent topic state
- *(project)* Color project names by their most urgent topic state
- *(cli)* Add short flags for common arguments

### Refactor

- *(list)* Move the per-project summary into a shared module
- *(list)* Roll topic states up to one project state
- *(render)* Make the human renderer delegate to the one field painter
## [0.11.0] - 2026-10-18

### Bug Fixes

- *(git-ops)* Keep unrelated staged files out of PI state-change commits
- *(inbox)* Replace INBOX.md atomically under a shared sidecar lock
- *(git-ops)* Never discard tracked edits in the cycle sync
- *(git-ops)* Refuse to move a branch checked out in another worktree
- *(git-ops)* State checkout refusals as facts
- *(umbod-cli)* State violations as facts without repair advice
- *(cycles)* Classify finalized cycles without relying on tags
- *(cycles)* Refuse destructive recovery on finalized cycles
- *(cycles)* Refuse to abort a cycle while finish-cycle holds its lock
- *(git-ops)* Refuse a colliding local file in checkout_branch
- *(init)* State init refusals as facts
- *(inbox)* Refuse to archive into a finalized cycle
- *(inbox)* State unmatched ids as facts
- *(inbox)* Refuse to acknowledge INBOX items outside a cycle
- *(validate)* Report a missing hash ref as an advisory, not drift
- *(topics)* Resolve a single topic without parsing its siblings
- *(next)* List a topic with an unreadable STATUS as excluded
- *(begin-cycle)* Refuse to start a cycle from a non-eligible state
- *(finish-cycle)* Complete an interrupted finish on re-run
- *(finish-cycle)* Persist the stall counter after the cycle is sealed
- *(cycles)* Never reuse a cycle number that has a tag
- *(topics)* Resolve a topic only by its exact directory name
- *(finish-cycle)* Refuse a finalized cycle whose sealed files are absent
- *(state)* Discard a staged stall counter when the counter is reset
- *(finish-cycle)* Reclaim the index entries and temp file of an interrupted run

### Features

- *(umbod-cli)* [**breaking**] Remove umbod repair and validate --fix
- *(validate)* [**breaking**] Detect topic/folder mismatch and leftover conflict markers
## [0.10.0] - 2026-09-24

### Bug Fixes

- *(list)* Error on an explicit --project/--directory that does not resolve
- *(discover)* Satisfy clippy manual_is_multiple_of in group_thousands
- *(discover)* Keep implementation rationale out of the --jobs help text
- *(discover,list)* Bound --jobs at 64 and mark (here) from inside a project

### Features

- *(list)* Add umbod list, the cross-project rung of the zoom ladder
- *(discover)* Walk the tree in parallel with -j/--jobs (default 4)
- *(discover)* Show a live scanning line on stderr during recursive walks
## [0.9.2] - 2026-08-27

### Bug Fixes

- *(pi)* Map missing-topic STATUS.md read to E_NOTFOUND
- *(llm)* Return E_REFUSED and E_ARGUMENT on begin-cycle and abort-cycle policy paths
- *(llm)* Map begin-cycle and abort-cycle lookup failures to E_NOTFOUND
- *(llm)* Map begin-cycle's pi-reviewed STATUS write to E_SCHEMA/E_IO
- *(pi)* Return E_REFUSED and E_ARGUMENT on PI lifecycle policy paths
- *(llm)* Map diff topic and cycle-range misses to E_NOTFOUND
- *(git-ops)* Surface a missing snapshot ref as E_NOTFOUND instead of E_INTERNAL
- *(shared)* Map questions read failures through map_questions_error
- *(shared)* Map shared read lookup and refusal paths to their documented codes
- *(llm)* Return E_REFUSED on finish-cycle escalation and lock-contention paths
- *(llm)* Map finish-cycle topic, cycle and STATUS lookups to E_NOTFOUND
- *(llm)* Name the topic instead of the path in finish-cycle STATUS contexts
- *(pi)* Map topic-enumeration failures to their documented E_IO and E_NOTFOUND codes
- *(pi)* Type repair's report lookup and validation failures
- *(pi)* Map show's QUESTIONS.md parse failure through map_questions_error
- *(ux)* Unify ambiguous topic-pattern refusal on E_REFUSED

### Refactor

- *(shared)* Add shared find_topic returning typed E_NOTFOUND
- *(ux)* Add exhaustive From<StatusError> for UmbodError
- *(ux)* Add delegating From<TopicsError> and From<ValidateError>
- *(git-ops)* Add open_repo_on_working_branch guard wrapper
- *(git-ops)* Add commit_single_file_change helper
- *(pi)* Adopt the shared repo-open and branch-guard helper
- *(pi)* Delegate state and priority commits to the shared helper
## [0.9.1] - 2026-08-26

### Bug Fixes

- *(ux)* Correct stale canon path in human.rs doc comment
- *(pi)* Return E_REFUSED instead of E_INTERNAL on lifecycle refusal paths
- *(discover)* Return typed E_NOTFOUND for a missing/non-directory root
- *(main)* Fail fast when --directory/--project resolves to a missing path
- *(main)* Require a genuine umbod project for every command except init/doctor/project/discover
- *(config)* Validate project add/reassign paths before storing

### Refactor

- *(paths)* Add shared absolutize/require_existing_dir helper
## [0.9.0] - 2026-08-25

### Bug Fixes

- *(umbod-config)* Treat empty UMBOD_CONFIG_DIR/XDG_CONFIG_HOME as unset
- *(umbod-project)* Make dry-run preview agree with --confirm on failure
- *(umbod-discover)* Skip invalid-slug basenames instead of aborting the batch
- *(umbod-discover)* Align scan semantics and require a real path
- *(umbod-cli)* Skip root resolution for project/discover, absolutize --project
- *(umbod-cli)* Isolate UMBOD_CONFIG_DIR in root-resolution skip test

### Features

- *(umbod-config)* Add toml/dirs deps and shared fs_util::write_atomic
- *(umbod-config)* Add config dir resolution and projects.toml load/save
- *(umbod-config)* Add ProjectRegistry CRUD with name validation
- *(umbod-cli)* Add global --directory/--project args
- *(umbod-cli)* Add project and discover command variants
- *(umbod-cli)* Wire project/discover peer modules and dispatch stubs
- *(umbod-project)* Add ProjectView and to_document rendering
- *(umbod-project)* Implement project CRUD run with --confirm preview/apply
- *(umbod-discover)* Scan for projects and model DiscoverView
- *(umbod-discover)* Implement discover run with --confirm batch register
- *(umbod-cli)* Add resolve_project_root from --project/--directory

### Refactor

- *(umbod-render)* Add emit_view view→mode→writer dispatch helper
- *(umbod-render)* Route repair output through emit_view
- *(umbod-render)* Route validate output through emit_view
- *(umbod-config)* Promote SLUG_PATTERN/validate_slug to matcher
- *(umbod-discover)* Add THREADS_DIR const and is_umbod_project predicate
- *(umbod-cli)* Thread resolved project root through all commands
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
