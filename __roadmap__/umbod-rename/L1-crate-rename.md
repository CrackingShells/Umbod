---
node: L1-crate-rename
status: planned
---

# Leaf L1 — Rename the Rust crate `wkas` → `umbod`

Scope: the crate at `skills/working-async/scripts/wkas/` (which moves to
`skills/umbod/scripts/umbod/` as part of L2's directory move — coordinate: L1
edits file *contents*; the directory move is owned by L2). For L1, operate on
the crate in place and let L2 perform the `git mv`. Token swaps: `wkas`→`umbod`,
`WKAS`→`UMBOD`.

## Deliverables

- `Cargo.toml`: `[package] name = "umbod"`, `[[bin]] name = "umbod"`, and the
  `description` rewritten to describe delegated-agency async work cycles (no
  "working-async" / "wkas" substring).
- `Cargo.lock`: the crate's own package entry `name = "umbod"`.
- `src/main.rs`, `src/lib.rs`, `src/cli.rs`: doc comments reference `umbod`.
- `src/cli.rs`: `#[command(name = "umbod")]`; `about` / `long_about` help text
  rewritten with no `wkas` / `working-async` substring.
- `build.rs` + the `env!()` read site in `src/cli.rs`: env var renamed
  `WKAS_VERSION` → `UMBOD_VERSION`.
- Git config keys: code reads/writes `umbod.pi.branch`, `umbod.agent.name`,
  `umbod.agent.email` (sites: `src/commands/doctor.rs`, `src/commands/pi/init.rs`,
  `src/git_ops.rs`). Sub-keys `pi`/`agent` unchanged.
- Neutral fallback commit identity string `wkas` → `umbod`.
- Snapshot refs namespace `refs/wkas/snapshots/…` → `refs/umbod/snapshots/…`
  (`src/git_ops.rs::snapshot_ref_name`).
- State dir `.wkas/` → `.umbod/` (`src/gitignore.rs`, `GITIGNORE_WKAS_ENTRIES`
  in `src/commands/pi/init.rs`).
- Sentinel markers `# wkas-managed` (and the `>>> wkas-managed … >>>` block)
  → `# umbod-managed` (`src/gitignore.rs`, `src/git_ops.rs::install_precommit_hook`).
- `cliff.toml`: header comment updated.
- Cycle tags `cycle/<slug>/<NNN>` left UNCHANGED (generic).

## Success Gates

- `cargo build --release` succeeds; the produced binary is named `umbod`.
- `cargo clippy` reports no new warnings/errors.
- Existing crate tests (`cargo test`) pass.
- `rg -i 'wkas|WKAS' src/ build.rs Cargo.toml cliff.toml` returns nothing
  (case-insensitive), except where a `wkas`→`umbod` migration string is
  intentionally referenced (none expected in the crate itself).
- `umbod --version` prints a version (confirms `UMBOD_VERSION` wired);
  `umbod --help` shows the new about text with no `wkas`/`working-async`.
