# A-1 Provenance Stamping

**Goal**: Embed git provenance (SHA, dirty-flag, source-dir, build-time) into the `wkas` binary so `wkas --version` carries the commit it was built from.
**Pre-conditions**:
- [ ] `wkas` source tree present at `skills/working-async/scripts/wkas/` with a Rust toolchain available
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ `wkas --version` output contains a 7+ char SHA matching the source HEAD it was built from [run]
- ⬜ `wkas --version` also surfaces the build timestamp and a dirty-tree indicator when built from an uncommitted tree [run]
**References**: [Approved plan §Track A · A-1](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — provenance env vars and the `0.1.0 (a1b2c3d, 2026-06-18)` target shape · [wkas Cargo.toml](../../skills/working-async/scripts/wkas/Cargo.toml) — current deps and `version = "0.1.0"`

## Step 1: Add build-time provenance via build.rs + vergen

**Goal**: Capture git SHA, dirty-flag, source dir, build timestamp, and crate version at build time and expose them as compile-time env vars.

**Implementation Logic**:
Add `vergen` (or `vergen-gix`) as a build-dependency in `Cargo.toml` and create a new `build.rs` at the crate root. `build.rs` emits the cargo instructions that bake these values into the binary:

1. `BUILD_GIT_SHA` — git HEAD short SHA of the source tree.
2. `BUILD_GIT_DIRTY` — whether the source tree had uncommitted changes at build.
3. `BUILD_SOURCE_DIR` — `env!("CARGO_MANIFEST_DIR")` so the binary remembers where it was built from (consumed later by `wkas doctor` staleness check A-2).
4. `BUILD_TIMESTAMP` — build time.
5. `CRATE_VERSION` — the `Cargo.toml` version.

WHY: a binary installed via `cargo install --path .` from a local tree currently has no way to know it is stale; embedding the source SHA + source dir is the prerequisite for A-2's staleness diagnosis. This step only embeds the data; the `--version` rendering is Step 2.

**Deliverables**: `skills/working-async/scripts/wkas/build.rs` (new; emits `cargo:rustc-env` lines for `BUILD_GIT_SHA`, `BUILD_GIT_DIRTY`, `BUILD_SOURCE_DIR`, `BUILD_TIMESTAMP`, `CRATE_VERSION`); `skills/working-async/scripts/wkas/Cargo.toml` (add `[build-dependencies] vergen`)
**Consistency Checks**: `cargo build && strings target/debug/wkas | grep -E '[0-9a-f]{7,40}'` (expected: PASS)
**Commit**: `build(wkas-provenance): embed git SHA, dirty-flag, source-dir and build-time via build.rs`

## Step 2: Render provenance in `wkas --version`

**Goal**: Make `wkas --version` print the embedded provenance in the `0.1.0 (<sha>, <date>)` shape.

**Implementation Logic**:
Override clap's default `--version` string so the long version interpolates the compile-time env vars from Step 1: `<CRATE_VERSION> (<BUILD_GIT_SHA>, <BUILD_TIMESTAMP>)`, appending a `dirty` marker when `BUILD_GIT_DIRTY` is set. Wire this through clap's `#[command(version = ...)]` (or a const built at compile time) on the top-level `Cli` parser in `src/main.rs`/`src/cli.rs` so it propagates to subcommands per the existing CLI contract.

WHY: the provenance is useless unless an operator (and A-2's `doctor`) can read it; the `--version` surface is the conventional place and is already documented as a global flag.

**Deliverables**: `skills/working-async/scripts/wkas/src/cli.rs` (version string const / `version` attribute interpolating the Step-1 env vars); `skills/working-async/scripts/wkas/src/main.rs` (top-level `Cli` `version` wired)
**Consistency Checks**: `cargo run -- --version | grep -E '[0-9a-f]{7,} '` (expected: PASS)
**Commit**: `feat(wkas-provenance): surface embedded git SHA and build-time in wkas --version`
