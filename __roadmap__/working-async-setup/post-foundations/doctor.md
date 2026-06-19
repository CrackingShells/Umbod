# A-2 wkas doctor Subcommand

**Goal**: Add a cross-platform `wkas doctor` subcommand that diagnoses binary staleness (from A-1 provenance) and environment sanity, rendered in conformance with the wkas output-UX canon.
**Pre-conditions**:
- [ ] `provenance.md` (A-1) done — `BUILD_SOURCE_DIR`, `BUILD_GIT_SHA`, `BUILD_GIT_DIRTY` are embedded and readable at runtime
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ On a fresh build, `wkas doctor` exits 0 [run] [behavioral]
- ⬜ After a source commit without rebuild, `wkas doctor` exits non-zero and prints a STALE line naming `cargo install --path <BUILD_SOURCE_DIR>` [run] [behavioral]
- ⬜ `wkas doctor --format json` emits a schema consistent with other `--format json` commands (no colour bytes, single-line envelope) [run] [static]
- ⬜ `wkas doctor` honours the ubiquitous `--format human|json|llm` flags and matches the canon: status as a coloured word (not a glyph), `▏` gutter, Title-case headings, no emoji [static]
**References**: [Approved plan §Track A · A-2](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — the doctor check-procedure pseudocode and UX-conformance mandate · [wkas-output-ux guidelines](../../../__canons__/wkas-output-ux/00-guidelines_v0.md) §Ch2 (output modes), §Ch4 (gutter & markers) · [tokens](../../../__canons__/wkas-output-ux/00-tokens_v0.md) (`c.active`/`c.attention`/`c.halted`, `m.gutter ▏`) · [wkas CLI](../../../skills/working-async/scripts/wkas/docs/cli.md) §2 (global flags), §3 (exit-code taxonomy)

## Step 1: Implement the `doctor` check procedure

**Goal**: Add a `Doctor` core that runs the staleness + environment-sanity checks and returns a structured result.

**Implementation Logic**:
Add a `doctor` command module that computes a result the renderer consumes. The check procedure (reproduced from the plan's A-2 block):

```
wkas doctor      # exit 0 = healthy; non-zero = action needed
CHECK 1 — staleness:
  if exists(BUILD_SOURCE_DIR) and is_git_repo(BUILD_SOURCE_DIR):
      cur = git -C BUILD_SOURCE_DIR rev-parse HEAD
      cur != BUILD_GIT_SHA   -> STALE  "rebuild: cargo install --path <BUILD_SOURCE_DIR>"
      BUILD_GIT_DIRTY        -> WARN   "built from dirty tree; provenance unreliable"
      else                   -> OK
  else                       -> UNKNOWN "source not at <BUILD_SOURCE_DIR>"
CHECK 2 — environment sanity:
  report wkas.pi.branch, presence of wkas.agent.name/email, current branch vs PI branch.
```

The result is a value (e.g. a `DoctorReport` with a `staleness: {Ok,Stale,Warn,Unknown}` field and an env-sanity block) — NOT printed inline — so the three render modes (Step 3) derive from one model, per the canon's "one ViewModel" invariant. Map staleness severity to exit code via the existing `WkasError` taxonomy (OK → 0; STALE/UNKNOWN → non-zero). Cross-platform by construction: the binary reads its own embedded source path and shells `git` against it; no `.sh`/Python.

**Deliverables**: `skills/working-async/scripts/wkas/src/commands/doctor.rs` (new; `Doctor` handler, `DoctorReport` + `Staleness` enum `{Ok, Stale, Warn, Unknown}`, `run()` returning the report); `skills/working-async/scripts/wkas/src/commands` mod wiring
**Consistency Checks**: `cargo build && cargo test doctor -- --list 2>/dev/null` (expected: PASS)
**Commit**: `feat(wkas-doctor): add staleness + environment-sanity check procedure`

## Step 2: Wire `doctor` into the CLI surface with ubiquitous flags

**Goal**: Register `doctor` as a subcommand under the correct clap help heading, accepting the ubiquitous global flags.

**Implementation Logic**:
Add the `Doctor` variant to the top-level clap `Commands` enum in `src/cli.rs`, placed under the appropriate `next_help_heading` (Shared / PI read — it is a diagnosis surface useful to both). It inherits the existing global `--no-color`, `--json`, and the documented `--format human|json|llm` selection, so no bespoke flags are introduced. Dispatch from `main.rs` into the Step-1 handler and translate the report's staleness severity into the process exit code through `WkasError`.

WHY: doctor is a new surface but must read as if it always belonged to the CLI — registering it through the same clap machinery and the same flag set is what the plan's UX mandate requires.

**Deliverables**: `skills/working-async/scripts/wkas/src/cli.rs` (`Commands::Doctor` variant + heading); `skills/working-async/scripts/wkas/src/main.rs` (dispatch arm → `doctor::run`, exit-code mapping)
**Consistency Checks**: `cargo run -- doctor --help | grep -qE -- '--format'` (expected: PASS)
**Commit**: `feat(wkas-doctor): register doctor subcommand honouring ubiquitous --format flags`

## Step 3: Render `doctor` in canon-conformant human/json/llm modes

**Goal**: Render the `DoctorReport` into the three modes matching the wkas output-UX canon.

**Implementation Logic**:
Add a renderer that turns the one `DoctorReport` into each mode, reusing the existing styler/token infrastructure:

- `human`: a `▏` (`m.gutter`) left-bar coloured by severity (`c.active` for OK, `c.attention` for WARN/dirty, `c.halted` for STALE); status is a **coloured word** ("ok"/"stale"/"warn"/"unknown"), never a glyph or emoji; Title-case section headings (`Staleness`, `Environment`); KV keys in `t.label` (dim); never UPPERCASE.
- `json`: a single-line envelope with serde field names, no colour bytes (canon Ch2 prohibition); schema shaped like other `--format json` commands.
- `llm`: terse, uncoloured, flat `key: value` lines with stable section labels.

Colour decision order is the locked `--no-color → NO_COLOR → isatty → on`; piping `doctor` to a file yields plain text.

WHY: the plan makes UX conformance a mandatory falsifiable post-condition — doctor's output must be indistinguishable in style from the rest of the CLI.

**Deliverables**: `skills/working-async/scripts/wkas/src/commands/doctor.rs` (render functions `render_human`/`render_json`/`render_llm` or integration with the shared `ux` renderer); reuse of `src/ux` styler + token roles
**Consistency Checks**: `cargo run -- doctor --format json | grep -qv $'\x1b\[' && cargo run -- doctor --format human | grep -qvE '✓|✗|⚠|⏸|🔒'` (expected: PASS)
**Commit**: `feat(wkas-doctor): render doctor in canon-conformant human/json/llm modes`
