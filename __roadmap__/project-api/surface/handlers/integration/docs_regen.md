# Docs regen + skill prose

**Goal**: Regenerate the generated `docs/cli.md` for the new command surface (hermetically) and update the hand-authored skill prose that enumerates commands.
**Pre-conditions**:
- [ ] All handlers merged; `07_project_discover.sh` + integration tests green
**Success Gates**:
- ⬜ `cargo run --example regen_docs -- --check` green after regeneration [run]
- ⬜ `cargo test --test help_smoke` green (no retired glyphs in `docs/cli.md`) [run]
- ⬜ `SKILL.md`/`references` mention `--project`/`--directory`, `umbod project`, `umbod discover` [static]
**References**: `examples/regen_docs.rs` (generator), `tests/help_smoke.rs` (guard), `docs/cli.md`, `skills/umbod/SKILL.md`, `skills/umbod/references/`

## Step 1: Regenerate cli.md hermetically

**Goal**: Splice real-binary examples for the new commands without touching the real `~/.config`.
**Implementation Logic**:
Ensure `examples/regen_docs.rs` sets `UMBOD_CONFIG_DIR` to a tempdir in its sandbox setup (alongside its existing `NO_COLOR`/git-identity determinism) so any `project`/`discover` example it captures is hermetic and reproducible; add representative `project`/`discover` invocations to the generated `**Examples**:` blocks if the doc's structure calls for them. Run `regen_docs -- --write`, then `-- --check` to confirm stability. Confirm existing `repair`/`validate` examples did not drift (they must not — `render_dispatch` preserved output).
**References**: `examples/regen_docs.rs:206+`; `tests/e2e/lib.sh` (determinism model it mirrors).
**Deliverables**: `examples/regen_docs.rs` (`UMBOD_CONFIG_DIR` sandbox + any new example invocations); `docs/cli.md` (regenerated).
**Consistency Checks**: `cargo run --example regen_docs -- --check && cargo test --test help_smoke` (expected: PASS)
**Commit**: `docs(umbod-docs): regenerate cli.md for project/discover surface`

## Step 2: Update skill prose

**Goal**: Bring hand-authored docs in line with the new surface.
**Implementation Logic**:
Update `skills/umbod/SKILL.md` and any `skills/umbod/references/*` that enumerate the command surface to describe the global `--directory`/`--project` args and the `umbod project` / `umbod discover` commands (including the `~/.config/umbod/projects.toml` registry and the `--confirm` idiom). Prose only — do not hand-edit generated `docs/cli.md` example blocks.
**References**: `skills/umbod/SKILL.md`; `skills/umbod/references/`.
**Deliverables**: `skills/umbod/SKILL.md`, `skills/umbod/references/*` (project-API prose).
**Consistency Checks**: `grep -rq -- '--project' skills/umbod/SKILL.md skills/umbod/references` (expected: PASS)
**Commit**: `docs(umbod-docs): document project API in SKILL and references`
