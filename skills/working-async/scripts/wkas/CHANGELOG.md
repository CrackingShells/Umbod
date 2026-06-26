# Changelog

All notable changes to the `wkas` binary are documented here.
Only commits that touch `skills/working-async/scripts/wkas/` are included.

## [0.4.0] - 2026-06-26

### Features

- *(wkas-begin-cycle)* Auto-checkout topic/<slug> instead of refusing
## [0.3.0] - 2026-06-19

### Features

- *(wkas-doctor)* Add staleness + environment-sanity check procedure
- *(wkas-doctor)* Register doctor subcommand honouring ubiquitous --format flags
- *(wkas-doctor)* Render doctor in canon-conformant human/json/llm modes
## [0.2.0] - 2026-06-18

### Bug Fixes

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
## [0.1.0] - 2026-05-05

### Features

- *(working-async)* Migrate cargo scaffold and state module from playbook
