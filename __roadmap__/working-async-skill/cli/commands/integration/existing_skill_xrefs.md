# Cross-skill integration with dirtree-rdm and committing-changes

**Goal**: Wire `wkas` to the two existing skills it composes with: `dirtree-rdm` for roadmap status updates, and the commit-message conventions of `committing-changes`.
**Pre-conditions**:
- [ ] Branch `task/cross-skill-integration` from `milestone/working-async-skill`
- [ ] `wkas finish-cycle` produces commits (from `cmd_llm_cycle`)
- [ ] `wkas init` is functional (from `cmd_pi_lifecycle`)
**Success Gates**:
- ✅ When a topic has a corresponding `__roadmap__/<slug>/`, `wkas finish-cycle` invokes `dirtree-rdm` to advance the relevant leaf's status
- ✅ `wkas init` ignores the absence of `__roadmap__/` (roadmaps are opt-in per the design)
- ✅ All commits produced by `wkas` follow Conventional Commits format with `scope = topic slug`
- ✅ `wkas` does NOT duplicate any logic from `dirtree-rdm` or `committing-changes`; cross-skill calls are subprocess invocations
**References**: [R01 §Cross-skill integration / §Promote to roadmap / §committing-changes compatibility](../../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: dirtree-rdm subprocess wiring

**Goal**: When a topic has a roadmap, finish-cycle updates roadmap nodes via `dirtree-rdm`.

**Implementation Logic**:
1. New module `src/integration/roadmap.rs`:
   - `pub fn topic_has_roadmap(slug: &str, project_root: &Path) -> bool` checks `__roadmap__/<slug>/README.md` exists.
   - `pub fn update_roadmap_node(slug, node_path, status: &str, project_root) -> Result<()>` shells out to `bash skills/managing-roadmaps/scripts/dirtree-rdm.sh update <node_path> <status>` and propagates errors.
2. In `cmd_llm_cycle::run_finish_cycle`, after writing cycle files, if `topic_has_roadmap(topic) && !args.roadmap_refs.is_empty()`: for each roadmap_ref, call `update_roadmap_node(slug, ref, derived_status)`. Status mapping: cycle outcome `Open` → no change (roadmap stays inprogress); `ProposedResolution` → `done`; `BlockedOnQuestions` → `blocked`; `Escalated` → leave at `inprogress`, the PI decides.
3. Tests in `tests/roadmap_integration.rs` use a fixture project containing both `__threads__/test-topic/` and `__roadmap__/test-topic/` (created via `dirtree-rdm init`).

**Deliverables**: `src/integration/roadmap.rs::{topic_has_roadmap, update_roadmap_node}`. Wiring in `run_finish_cycle`. `tests/roadmap_integration.rs`.
**Consistency Checks**: `cargo test --release roadmap_integration` (expected: PASS)
**Commit**: `feat(working-async): wire finish-cycle to dirtree-rdm for roadmap node updates`

---

## Step 2: Conventional Commits scope discipline

**Goal**: Every commit produced by `wkas` is `committing-changes`-compatible.

**Implementation Logic**:
1. Module-level constant `COMMIT_SCOPE_FORMAT`: every wkas-generated commit uses `<type>(<topic-slug>): <message>`.
2. Audit existing commit-string call sites in the codebase and ensure they use a centralized `commits::format_message(commit_type, slug, message)` helper.
3. Cycle-boundary commit format: `chore(<slug>): close cycle-NNN`.
4. State-transition commits (from pause/resume/close): `chore(<slug>): state change <from> → <to>`.
5. Init commit: `feat(<slug>): scaffold topic`.
6. Document in the `working-async/SKILL.md` (handled in `skill_md.md` leaf) that intra-cycle commits authored by the LLM agent should also use this scope discipline — but `wkas` itself only enforces format on its own commits.
7. Tests in `tests/commit_format.rs` parse commit messages from a synthetic cycle and assert format conformance.

**Deliverables**: `src/commits.rs::format_message`, central call-site refactor, `tests/commit_format.rs`.
**Consistency Checks**: `cargo test --release commit_format` (expected: PASS)
**Commit**: `refactor(working-async): centralize commit message formatting per committing-changes`
