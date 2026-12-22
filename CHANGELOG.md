# Changelog

All notable changes to the `umbod` plugin are documented here.
Only commits that touch the plugin — `skills/**` and the root manifests — are included.

## [0.15.0] - 2026-12-22

### Bug Fixes

- *(umbod-inbox)* Align entry-key tests with the header-pair boundary rule
- *(umbod-inbox)* Peel a heading prefix only from a heading-only block
- *(umbod-show)* Preview INBOX entries from the body, not the header
- *(umbod-inbox)* Name the INBOX file when an entry key is unknown

### Features

- *(umbod-inbox)* Mint key index before the entry timestamp
- *(umbod-inbox)* Add --overwrite and targeted --append with --topic/-t --id/-i
- *(umbod-inbox)* Add the inbox model module
- *(umbod-show)* Show inbox entry keys next to ack ids
- *(umbod-inbox-ack)* Accept entry keys alongside SHA ids
- *(umbod-inbox)* Give umbod inbox the answer grammar

### Refactor

- *(umbod-inbox)* Route every INBOX writer through the inbox module
- *(umbod-inbox)* Read show and inbox-ack through the inbox module
- *(umbod-inbox)* Keep inbox argument refusals beside the handler
## [0.14.0] - 2026-12-18

### Bug Fixes

- *(doctor)* Accept clap's default parsing for UMBOD_OFFLINE
- *(doctor)* Never call an unverified install the latest release

### Features

- *(doctor)* Classify the install source at build time
- *(doctor)* Check crates.io for a newer release
- *(doctor)* Report the install source and the update status
- *(doctor)* Render the install and update sections
## [0.13.0] - 2026-12-08

### Features

- *(plugin)* Ship umbod as a plugin for three agent ecosystems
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
## [0.4.0] - 2026-06-26

### Features

- *(wkas-begin-cycle)* Auto-checkout topic/<slug> instead of refusing
## [0.3.0] - 2026-06-19

### Bug Fixes

- *(wkas-async-setup)* Replace wkas-verb-matching prose in SKILL.md description to avoid false positive in verb-surface gate

### Features

- *(wkas-doctor)* Add staleness + environment-sanity check procedure
- *(wkas-doctor)* Register doctor subcommand honouring ubiquitous --format flags
- *(wkas-doctor)* Render doctor in canon-conformant human/json/llm modes
- *(wkas-async-setup)* Author SKILL.md orchestrator with A0–A10 STRIPS spine
- *(wkas-async-setup)* Encode PI-ownership guardrail and structural-only PI gates in SKILL.md
- *(wkas-async-setup)* Author setup-interview question bank and cadence map
- *(wkas-async-setup)* Add PI-ownership guardrail and fresh-vs-mid-flight probe to setup-interview
- *(wkas-async-setup)* Author routine-prompt template with verb-surface validation
- *(wkas-async-setup)* Add cadence self-gating and runtime-agnostic scheduling to routine-prompt
- *(wkas-async-setup)* Author preflight doctor-reading and verb-surface checks
- *(wkas-async-setup)* Add run-once pre-approval and liveness caveat to preflight
- *(wkas-async-setup)* Author INTENT.template.md PI-brief skeleton
## [0.2.0] - 2026-06-18

### Bug Fixes

- *(working-async)* Reconcile verifier verdict vocabulary across references
- *(working-async)* Scope ack-commit tree to PI files via scratch index
- *(working-async)* Keep on-disk index and topic-branch creation consistent post-scaffold
- *(wkas)* Enforce HEAD on main for PI mutating commands
- *(wkas)* Stop pre-commit hook from rejecting mid-cycle commits

### Features

- *(working-async)* Implement topic enumeration and INTENT/INBOX I/O
- *(working-async)* Add QUESTIONS.md parser with open/answered classification
- *(working-async)* Implement wake-time topic selection ranking
- *(working-async)* Add worktree-per-topic management
- *(working-async)* Add hidden snapshot refs for PI file diffs
- *(working-async)* Add lightweight tagging for cycle boundaries
- *(working-async)* Add idempotent pre-commit hook installer
- *(working-async)* Add cycle directory lifecycle helpers
- *(working-async)* Add immutable cycle file writers with frontmatter validation
- *(working-async)* Add cycle directory immutability hash check
- *(working-async)* Add concurrent-PI-edit drift detection at finish-cycle
- *(working-async)* Add per-invariant validation primitives
- *(working-async)* Aggregate validations into project-wide reports
- *(working-async)* Add constrained --fix for schema-level repairs only
- *(working-async)* Implement wkas init with worktree + hook installation
- *(working-async)* Implement pause, resume, reopen, close commands
- *(working-async)* Implement priority command
- *(working-async)* Implement wkas status and show
- *(working-async)* Implement asks and next commands
- *(working-async)* Wire validate and repair commands
- *(working-async)* Add log and search-reports commands
- *(working-async)* Implement wkas ack as resolution-shaped signal
- *(working-async)* Implement wkas inbox --append with flock
- *(working-async)* Add cross-topic questions dashboard
- *(working-async)* Implement wake and diff commands
- *(working-async)* Implement begin-cycle with orphan handling
- *(working-async)* Implement atomic finish-cycle with drift detection
- *(working-async)* Implement abort-cycle for crash recovery
- *(working-async)* Implement wkas ask with auto-incremented Q-IDs
- *(working-async)* Implement two-phase inbox-ack with archive trail
- *(working-async)* Add terminal-aware color subsystem honoring NO_COLOR and LS_COLORS
- *(working-async)* Add --json output mode across all read commands
- *(working-async)* Standardize error formatting and mutating-command success summaries
- *(working-async)* Scaffold skill dir and author SKILL.md
- *(working-async)* Write folder-spec reference
- *(working-async)* Write cycle-protocol reference
- *(working-async)* Write git-discipline reference
- *(working-async)* Write honesty-contract reference
- *(working-async)* Write verifier-mandate reference
- *(working-async)* Write wkas-cli command reference
- *(working-async)* Wire finish-cycle to dirtree-rdm for roadmap node updates
- *(working-async)* Add CommitType::PiAck for PI-acknowledgement commits
- *(working-async)* Wkas ack commits pending PI file edits with pi-ack type
- *(working-async)* Wkas init scaffolds and commits on main, no worktree
- *(working-async)* Gitignore .wkas/ runtime-state by default
- *(working-async)* Wkas inbox-ack commits cleared INBOX and consumed archive
- *(working-async)* Finish-cycle stages and commits --artifacts paths
- *(working-async)* Expose InboxEntryView and short-id helpers in inbox_ack
- *(working-async)* Wkas wake exposes INBOX entries with SHA-256 ids
- *(working-async)* Wkas show exposes INBOX entries with SHA-256 ids
- *(working-async)* Wkas ask --hard flag with soft default and FSM-derived blocking
- *(working-async)* Add references/wkas-patterns.md — LLM cookbook
- *(working-async)* Wkas inbox-ack --items accepts space-separated values
- *(working-async)* Wkas finish-cycle refuses on untraced working tree
- *(wkas)* Add assert_head_on_main helper
- *(wkas)* Reject staged paths under tagged cycle dirs at commit time
- *(wkas)* Protect INTENT.md from worker writes on topic branches
- *(wkas)* Begin-cycle merges main into topic before opening
- *(wkas)* Finish-cycle merges topic back to main with --no-ff
- *(wkas)* Fold asks digest into questions read mode
- *(wkas)* Add set_answer in-place QUESTIONS.md writer
- *(wkas)* Add questions --answer CLI surface
- *(wkas)* Wire questions --answer handler with main-branch gate
- *(wkas)* Add pi-reviewed state to make PI acks explicit
- *(wkas-output-ux)* Add Document/Block/Field output model
- *(wkas-output-ux)* Add tier painting to ux::color as the single color authority
- *(wkas-output-ux)* Add --format flag and OutputMode resolution
- *(wkas-output-ux)* Add JsonRenderer envelope wrapper
- *(wkas-output-ux)* Add minimal markdown-to-ANSI renderer
- *(wkas-output-ux)* Add HumanRenderer for the Document model
- *(wkas-output-ux)* Add LlmRenderer for the Document model
- *(wkas-output-ux)* Add ShowView::to_document for human/llm rendering
- *(wkas)* Add Field::Severity variant and wire severity colouring into status
- *(wkas-output-ux)* Colour state transitions in mutating summaries
- *(wkas-output-ux)* Add stderr-aware colour detection
- *(wkas-commit-identity)* Add AuthorOverride parsing
- *(wkas-commit-identity)* Add role-aware signature resolvers
- *(wkas-commit-identity)* Add --author override to PI commands
- *(wkas-commit-identity)* Attribute LLM cycle commits to the agent
- *(wkas-commit-identity)* Attribute inbox-ack commit to the agent
- *(wkas-pi-branch-config)* Add working_branch resolver
- *(wkas-pi-branch-config)* Gate init on the configured working branch
- *(wkas-pi-branch-config)* Resolve branch in begin-cycle sync
- *(wkas-pi-branch-config)* Resolve branch in finish-cycle merge-back
- *(wkas-provenance)* Surface embedded git SHA and build-time in wkas --version
- *(wkas-semver)* Cut first automated version bump past v0.1.0 with generated changelog

### Refactor

- *(working-async)* Centralize commit message formatting per committing-changes
- *(working-async)* Drop worktree-management API from git_ops
- *(working-async)* Make wkas init stub side-effect-free pre-rewrite
- *(working-async)* Wake returns manifest only, no working-tree switch
- *(working-async)* Relocate branch-alignment check from validate to begin-cycle
- *(working-async)* Drop concurrent-PI-edit drift check from finish-cycle
- *(working-async)* Relocate wkas-cli.md to scripts/wkas/docs/cli.md
- *(working-async)* SKILL.md as TOC + compact 3-rule team-leader section
- *(working-async)* Rename --worklog-file to --worklog for flag homogeneity
- *(working-async)* Strict L3 gate; collapse dual-commit flow
- *(wkas)* Extract merge_no_ff helper into git_ops
- *(wkas)* Remove asks command in favor of questions
- *(wkas)* Drop redundant pre-parse in questions answer handler
- *(wkas-output-ux)* Thread OutputMode and ColorConfig to all handlers
- *(wkas-output-ux)* Route renderer colour through ux::color painters
- *(wkas-output-ux)* Model wkas show as a ShowView serialised to JSON
- *(wkas-output-ux)* Render wkas show human/llm via shared renderers
- *(wkas-output-ux)* Model search-reports as a serialisable view
- *(wkas-output-ux)* Render search-reports via shared renderers
- *(wkas-output-ux)* Model wkas log as a serialisable LogView
- *(wkas-output-ux)* Render wkas log via shared renderers
- *(wkas-output-ux)* Model wkas diff as a serialisable view over a writer
- *(wkas-output-ux)* Model wkas wake output as a serialisable view
- *(wkas-output-ux)* Render wkas wake via shared renderers; drop the × glyph
- *(wkas)* Collapse pi/show, search_reports, and shared/log to single writer entry point each
- *(wkas)* Collapse llm/diff, llm/wake, and pi/status to single writer entry point each
- *(wkas)* Remove stale pub-use re-exports from render/mod.rs and delete severity_sgr
- *(wkas-output-ux)* Model wkas questions reads as a serialisable view
- *(wkas-output-ux)* Render wkas questions reads via shared renderers; drop Styler
- *(wkas-output-ux)* Model wkas next as a serialisable NextView
- *(wkas-output-ux)* Render wkas next via shared renderers; drop Styler
- *(wkas-output-ux)* Delete legacy Styler module; ux::color is the sole color authority
- *(wkas-output-ux)* Model validate/repair outputs as serialisable views
- *(wkas-output-ux)* Render validate/repair via shared renderers
- *(wkas-output-ux)* Render mutating success via green gutter, drop the checkmark
- *(wkas-output-ux)* Route LLM mutating commands through the shared success formatter
- *(wkas-output-ux)* Render errors with a red gutter and coloured code
- *(wkas-output-ux)* Delete dead symbols module; resolve mod ux allow
- *(wkas-commit-identity)* Resolve PI commit identity from git config
- *(wkas-commit-identity)* Thread caller signature through cycle git helpers
- *(wkas-pi-branch-config)* Gate HEAD on configured working branch
## [0.1.0] - 2026-05-05

### Features

- *(working-async)* Migrate cargo scaffold and state module from playbook
