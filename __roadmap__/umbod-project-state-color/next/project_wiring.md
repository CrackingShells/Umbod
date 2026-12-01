# Project Wiring

**Goal**: `umbod project` (list and show) reads the shared summary, colors names by `state`, carries `state` in JSON and LLM output, never aborts on a bad entry, and the docs say so.
**Pre-conditions**:
- [ ] `shared_summary_and_render` merged `--no-ff` into the integration branch; task branch cut from that tip
- [ ] `summarize_registry`, `ProjectSummary::state` and `Field::StatedId` exist on the tip (read their docs before wiring)
**Success Gates**:
- ⬜ `src/commands/project.rs` calls the shared walk (list mode) and the shared per-entry summary (show mode); it contains no topic enumeration, no QUESTIONS.md read and no rollup of its own [static]
- ⬜ `umbod project --json` entries are `{name, path, state}`; `path` is byte-identical to the v0.11.0 output (the registered path as stored); mutating ops' JSON is byte-identical to v0.11.0 [run]
- ⬜ `umbod project` exits 0 with `state: null` for a missing / not-a-project / unreadable entry [run]
- ⬜ For one registry, `project --json` and `list --json` give the same name → state map (asserted in a test) [run]
- ⬜ G3 (cross-command), G4 (project), G5 (project) each seen red under the named mutation; listed in the leaf report [behavioral]
- ⬜ `docs/cli.md` regenerated via `regen_docs --write`, `--check` green; `skills/umbod/references/umbod-patterns.md` rows for `list` and `project` mention the name color and the `state` key [run] [static]
**References**: [Campaign Gotchas](../README.md) — locked design; [shared_summary_and_render](../shared_summary_and_render.md) — the module this leaf consumes

## Step 1: Put `umbod project` on the shared summary
**Goal**: List and show modes of `umbod project` show the rolled-up state, from the same code `list` uses.
**Implementation Logic**:
GUARDS FIRST, strengthening in place:
- G4/G5 (project): strengthen `list_view_nonempty_produces_table` in `src/commands/project.rs` — entries with `state = Some(Active)` and `None` and names of different lengths; human color forced on: names wrapped in the `Active` SGR / muted SGR, `path` column starts at the same visible offset on every row; LLM render states `state=active` / the `None` spelling L1 chose. Strengthen `show_view_produces_callout_and_key_values` to assert a `state` key-value row. Mutations: build the name as `Field::Id` → red; drop the show-mode `state` row → red.
- G3 (cross-command) in `tests/cmd_list.rs`: in `list_state_overlay_counts_hard_not_soft_questions`, also run `project --json` on the same registry and assert its name → state map equals `list --json`'s. In `list_unhealthy_projects_do_not_abort`, also run `project --json` and assert exit 0 and `state` is `null` for every unhealthy entry. In `tests/cmd_project.rs` `json_mode_round_trips_the_view`, assert `entries[0]` has a `state` key (its fixture has no topics → `null`). Mutation: compute `project`'s state with its own loop that skips the overlay → cross-command assertion red; propagate `resolved_path()?` → unhealthy assertion red.
Then implement: `ProjectEntryView` gains `pub state: Option<TopicState>`. List mode builds entries from `summarize_registry` (name, `registered_path.display()` for `path` — NOT the resolved path, so `path` stays byte-identical — and `summary.state`). Show mode summarizes the one named entry through the SAME shared per-entry function the walk uses (expose it from `project_summary.rs` if L1 kept it private; do not re-implement). Name cells become `Field::StatedId`; show mode adds a `state` row (`Field::State(s)` when `Some`, a plain `-` when `None`). Mutating ops are untouched: no summary call, `entries` stays empty. The trailing `Health and attention: umbod list` line stays.
**Deliverables**: `src/commands/project.rs` — `ProjectEntryView::state`, list and show arms of `run` on the shared summary, `StatedId` name cells, show-mode `state` row; `src/commands/shared/project_summary.rs` — the per-entry summary made `pub(crate)` if needed; `tests/cmd_list.rs`, `tests/cmd_project.rs` — strengthened tests named above
**Consistency Checks**: `env -u LS_COLORS cargo test --test cmd_project --test cmd_list` (expected: PASS); `env -u LS_COLORS cargo test --lib project` (expected: PASS)
**Commit**: `feat(project): color project names by their most urgent topic state`

## Step 2: Regenerate the CLI docs and update the skill reference
**Goal**: Docs match the shipped behaviour, generated where generated.
**Implementation Logic**:
`cargo build --release && cargo run --example regen_docs -- --write --bin "${CARGO_TARGET_DIR:-target}/release/umbod"`, then the same with `--check`. Never hand-edit an Examples block in `docs/cli.md`; if prose outside Examples blocks describes `project --json` as `{name, path}` only or calls it byte-identical, update that prose. In `skills/umbod/references/umbod-patterns.md`, extend the `umbod list` and `umbod project` rows (around lines 306 and 314) with one clause each: the name is colored by its most urgent topic state (precedence as in Gotchas, one short phrase) and `--json` carries `state`. Check `skills/umbod/SKILL.md` around line 84 and `__canons__/wkas-output-ux/` for any statement that `project` is a pure registry view or lists `Field` variants; update only if one exists. Do NOT touch `Cargo.toml` version or `CHANGELOG.md`.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md` — regenerated; `skills/umbod/references/umbod-patterns.md` — `list` and `project` rows
**Consistency Checks**: `cargo build --release && cargo run --example regen_docs -- --check --bin "${CARGO_TARGET_DIR:-target}/release/umbod"` (expected: PASS); `env -u LS_COLORS cargo test --test help_smoke` (expected: PASS); `git diff --quiet d689558 -- Cargo.toml CHANGELOG.md` (expected: PASS)
**Commit**: `docs(project): document state-colored project names and the state key`
