# Docs Sync

**Goal**: The hand-maintained prose of `docs/cli.md` names the new short flags wherever it lists a command's flags.
**Pre-conditions**:
- [x] Letters locked in campaign Gotchas (the edit does not depend on the code leaf's diff)
**Success Gates**:
- ✅ `cargo build --release && cargo run --example regen_docs -- --check --bin "${CARGO_TARGET_DIR:-target}/release/umbod"` passes from the crate dir (Examples blocks untouched) [run] (deferred to the integrated gates: the leaf touched no Examples block)
- ✅ `grep -nE -- '-t/-i/--status|\[--topic <slug>\]' skills/umbod/scripts/umbod/docs/cli.md` prints nothing (stale flag lists gone) [static]
- ✅ Every new short of the locked table appears in `docs/cli.md` in the file's own `-x, --long` convention at least once: `for f in "-p, --project" "-C, --directory" "-F, --format" "-A, --author" "-d, --detailed" "-e, --explain" "-c, --cycle" "-t, --topic" "-a, --append" "-s, --status" "-f, --full" "-o, --outcome" "-n, --next-decision" "-r, --recursive"; do grep -qF -- "$f" skills/umbod/scripts/umbod/docs/cli.md || echo "missing $f"; done` prints nothing [static]
**References**: [Campaign Gotchas](README.md) — locked table and the docs rule

## Step 1: Update docs/cli.md prose
**Goal**: Synopses, flag bullets, §1 quick reference, §2 global flags and "The `--author` flag" show `-x, --long` (the file's convention; `-t/-i/-s` style in running prose) for every new short.
**Implementation Logic**:
Coordinator edits by hand (small prose work). Only prose outside `**Examples**:` blocks. Check `skills/umbod/SKILL.md` and `skills/umbod/references/` for any place that enumerates short flags (e.g. `-t/-i/--status`); fix only those, keep long forms elsewhere.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md` — §1 `questions` row, §2 bullets for `--project`, `--directory`, `--format`, "The `--author` flag" section, Synopsis and flag bullets of status, next, log, search-reports, inbox, questions, finish-cycle, discover and the author-taking commands
**Consistency Checks**: the three Success Gates above (expected: PASS)
**Commit**: `docs(cli): document the new short flags`
