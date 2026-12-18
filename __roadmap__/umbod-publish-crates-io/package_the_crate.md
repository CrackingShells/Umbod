# Package the crate for crates.io

**Goal**: `umbod` carries the metadata crates.io requires, ships a small tarball without its tests and docs, and a `make package` gate proves it packages and builds from the tarball.
**Pre-conditions**:
- [ ] Integration branch clean at the campaign's starting commit; `cargo +1.88 --version` works
- [ ] `https://crates.io/api/v1/crates/umbod` answers 404
**Success Gates**:
- ⬜ `python3 -c "import tomllib; p=tomllib.load(open('skills/umbod/scripts/umbod/Cargo.toml','rb'))['package']; assert 'publish' not in p and p['rust-version']=='1.88' and p['readme']=='README.md' and p['repository']=='https://github.com/CrackingShells/Umbod' and 1<=len(p['keywords'])<=5 and p['categories']"` exits 0 [static]
- ⬜ `cargo package --locked --list --manifest-path skills/umbod/scripts/umbod/Cargo.toml | grep -Ec '^(tests|docs)/'` prints `0` and the same listing contains `src/assets/worklog_template.md`, `build.rs`, `Cargo.lock` and `README.md` [run]
- ⬜ `make package` exits 0 on a clean tree: it packages and builds the crate from its own tarball [run]
- ⬜ `cargo +1.88 check --locked --manifest-path skills/umbod/scripts/umbod/Cargo.toml` exits 0, so the declared `rust-version` is true [run]
- ⬜ `ls -l target/package/umbod-*.crate` (under the shared `CARGO_TARGET_DIR`) shows a file smaller than 400 KiB [run]
**References**: [R01 §A](~/.claude/plans/i-have-kept-umbod-delightful-platypus.md) — packaging design; [R04 Cargo.toml](../../skills/umbod/scripts/umbod/Cargo.toml) — the manifest being edited

## Step 1: Describe the crate for crates.io
**Goal**: Make the manifest publishable and keep the tarball to what a build needs.
**Implementation Logic**:
In `skills/umbod/scripts/umbod/Cargo.toml`: delete `publish = false`; add `repository` and `homepage` (both `https://github.com/CrackingShells/Umbod`), `readme = "README.md"`, `keywords` (at most five, for example `agents`, `fsm`, `workflow`, `delegation`, `cli`), `categories = ["command-line-utilities", "development-tools"]`, `rust-version = "1.88"` (the highest `rust-version` among the 181 locked packages is 1.88.0, from `time` and `vergen-gitcl`; confirm with `cargo metadata --format-version 1 --locked`), and `include = ["src/**", "build.rs", "Cargo.toml", "Cargo.lock", "README.md"]`. `tests/` (1.3 MB, needs git fixtures) and `docs/` (128 KB, read by nothing in `src/`) stay out; `Cargo.lock` stays in so `cargo install --locked` reproduces the tested dependency set. `license = "AGPL-3.0-or-later"` is already correct. Do not touch `[dependencies]`: the next level owns them. `examples/regen_docs.rs` falls out of the package; cargo only auto-discovers examples that exist, so confirm `cargo package` still succeeds rather than assume it.
**Deliverables**: `skills/umbod/scripts/umbod/Cargo.toml` — keys `repository`, `homepage`, `readme`, `keywords`, `categories`, `rust-version`, `include`; `publish` removed
**Consistency Checks**: `python3 -c "import tomllib; p=tomllib.load(open('skills/umbod/scripts/umbod/Cargo.toml','rb'))['package']; assert 'publish' not in p and p['rust-version']=='1.88' and p['include'] and len(p['keywords'])<=5"` (expected: PASS)
**Commit**: `build(crate): describe the crate for crates.io`

## Step 2: Write the crate README
**Goal**: Give the crates.io page a short, true front door that points at everything else.
**Implementation Logic**:
Create `skills/umbod/scripts/umbod/README.md`, at most 40 lines: what umbod is in two sentences (an FSM over delegated work cycles between a principal and an agent, driven by the `umbod` CLI); `cargo install umbod --locked` as the install; `umbod doctor` as the check; a line saying a Rust toolchain is required; links to the repository, to the plugin install section of the root README, to `docs/cli.md` and to the issue tracker on GitHub (absolute `https://github.com/CrackingShells/Umbod/...` URLs, because the crate page has no checkout to resolve relative links against). The root README refactor belongs to `install_docs`; this file does not wait for it and does not duplicate the plugin instructions, it links them.
**Deliverables**: `skills/umbod/scripts/umbod/README.md` — sections `Install`, `Check`, `More`
**Consistency Checks**: `test "$(wc -l < skills/umbod/scripts/umbod/README.md)" -le 40 && grep -q 'cargo install umbod --locked' skills/umbod/scripts/umbod/README.md && grep -q 'https://github.com/CrackingShells/Umbod' skills/umbod/scripts/umbod/README.md` (expected: PASS)
**Commit**: `docs(crate): add the crates.io README`

## Step 3: Gate the package with a make target
**Goal**: One command a human, an agent and CI run to prove the crate packages and builds from its tarball.
**Implementation Logic**:
Add a `package` target to the root `Makefile`, beside `test` and `docs`, and list it in `.PHONY`: `cargo package --locked --manifest-path $(CARGO_MANIFEST)`. `cargo package` verifies by unpacking the tarball under the target directory and building it, so a missing file or a path that escapes the crate fails here and not on the release. No `--allow-dirty`: the gate is meant to run on a committed tree, and a target that tolerates a dirty tree is not a gate. Keep the Makefile's own rule that no target rewrites a tracked file; `cargo package` writes only under `target/`. Run the gate once and record the tarball size in the leaf's Progress notes.
**Deliverables**: `Makefile` — target `package`, `.PHONY` entry
**Consistency Checks**: `make -n package | grep -q 'cargo package --locked'` (expected: PASS); `make package` on the committed tree (expected: PASS)
**Commit**: `build(crate): gate the crate package with a make target`
