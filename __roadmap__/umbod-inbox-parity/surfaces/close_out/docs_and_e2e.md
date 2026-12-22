# Docs and e2e realignment

**Goal**: Every doc and e2e script describes the shipped inbox surface: umbod-only writes, `N-` keys, the `answer` grammar, and ack by SHA or key. Verifier: no (mechanical; merged on the implementer's report).
**Pre-conditions**:
- [x] `grep -q "inbox_mode" skills/umbod/scripts/umbod/src/cli.rs && grep -q "pub key: Option<String>" skills/umbod/scripts/umbod/src/commands/llm/inbox_ack.rs` → PASS (both surface leaves merged).
**Success Gates**:
- ✅ [static] `! grep -rn "Either by editing the file\|append unstructured notes" skills/umbod/references`.
- ✅ [static] `! grep -rnE "umbod inbox [a-z_][a-z0-9_-]* (-a|--append)" skills/umbod/references skills/umbod/scripts/umbod/docs skills/umbod/scripts/umbod/tests/e2e skills/umbod-setup` (no doc teaches the legacy shape).
- ✅ [run] Each `skills/umbod/scripts/umbod/tests/e2e/0*.sh` exits 0, run as its header documents.
**References**: Approved plan §"L3". Files: `skills/umbod/scripts/umbod/docs/cli.md` (`umbod inbox`, `umbod inbox-ack`, `umbod show` sections), `skills/umbod/scripts/umbod/examples/regen_docs.rs`, `skills/umbod/references/folder-spec.md` §2, §7, §9, `skills/umbod/references/umbod-patterns.md` §3, §7, `skills/umbod/references/cycle-protocol.md` (the INBOX row of the Decide table), `skills/umbod-setup/` references, `skills/umbod/scripts/umbod/tests/e2e/0*.sh`.

## Step 1: Reference docs and the CLI doc
**Goal**: The docs match `umbod inbox --help` and `umbod inbox-ack --help`.
**Implementation Logic**:
- `folder-spec.md`:
  - §2 role table, §7 rules and example, §9: INBOX is written only through `umbod inbox`;
  - the entry shape `N-NNN` / timestamp / `[re: cycle-NNN ]body`, separated by blank lines;
  - keys identify an entry only within the current round;
  - the PI edits with `-i KEY --add|--replace|--remove`.
- `umbod-patterns.md` §3 and §7, and the INBOX row in `cycle-protocol.md`: ack by the SHA from `show` (guarded); a key is accepted but unguarded.
- `docs/cli.md`: rewrite the `umbod inbox` synopsis, modes table and examples in the style of the `umbod answer` section; update `inbox-ack` (items accept keys) and `show` (key field). Regenerate the examples with `cargo run --example regen_docs`, if that is how the file is maintained.
- `umbod-setup` references: only where they cite the old form.
- Do not touch `CHANGELOG.md` (generated).
**Deliverables**: `skills/umbod/references/folder-spec.md`, `skills/umbod/references/umbod-patterns.md`, `skills/umbod/references/cycle-protocol.md`, `skills/umbod/scripts/umbod/docs/cli.md`, `skills/umbod-setup/**` (only if needed).
**Consistency Checks**: `! grep -rn "Either by editing the file" skills/umbod/references` (expected: PASS)
**Commit**: `docs(umbod-inbox): document the inbox grammar, keys and umbod-only writes`

## Step 2: e2e scripts
**Goal**: The end-to-end scenarios exercise the new surface.
**Implementation Logic**:
Switch every `umbod inbox <topic> --append "…"` in `tests/e2e/0*.sh` to `umbod inbox -t <topic> "…"`. Run each script as its header documents and record exit codes in the report. Do not add new e2e scenarios.
**Deliverables**: `skills/umbod/scripts/umbod/tests/e2e/0*.sh`.
**Consistency Checks**: `! grep -rnE "umbod inbox [a-z_][a-z0-9_-]* (-a|--append)" skills/umbod/scripts/umbod/tests/e2e` (expected: PASS)
**Commit**: `test(umbod-e2e): drive inbox through the new grammar`
