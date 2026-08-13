# Docs realignment

**Goal**: Rewrite every doc and reference that describes the retired grammar or the old question lifecycle so prose matches the shipped v0.8.0 surface (plan §doc ownership, D2/D7/D9).
**Pre-conditions**:
- [ ] All three L2 leaves merged; the new verbs exist on the built binary.
- [ ] Stale references still present: `grep -rlE 'umbod ask [a-z_-]+ "' skills/umbod/SKILL.md skills/umbod/references/*.md skills/umbod/scripts/umbod/docs/cli.md` → returns the files to fix.
- [ ] `grep -q "LLM never edits an existing question" skills/umbod/references/folder-spec.md` → PASS (false claim still present).
**Success Gates**:
- ⬜ [static] No positional `umbod ask <topic> "..."` remains in `SKILL.md`, `references/{cycle-protocol,honesty-contract,umbod-patterns,folder-spec}.md`, or `docs/cli.md`.
- ⬜ [static] `docs/cli.md` documents read-only `questions` (with `-t/-i/--status/--show`), the `answer` verb, and `ask --revise/--withdraw`; `folder-spec.md` §6 documents the `*dismissed:*` line and corrects the "never edits" claim.
- ⬜ [run] Every `umbod <verb>` documented in `docs/cli.md` passes `<verb> --help` (exit 0).
**References**: Approved plan §"Doc ownership"; targets `skills/umbod/scripts/umbod/docs/cli.md`, `skills/umbod/SKILL.md`, `skills/umbod/references/{cycle-protocol,honesty-contract,umbod-patterns,folder-spec}.md`.

## Step 1: Rewrite cli.md for the new command surface
**Goal**: The canonical CLI reference matches the shipped verbs.
**Implementation Logic**:
Rewrite the `umbod questions` section to read-only (synopsis, `-t/-i/--status/--show/--full`, exit codes, examples); retire `--all/--open/--answered`. Add a new `umbod answer` section (four modes, working-branch gate, auto-fill dismissal text, ambiguity behaviour). Extend the `umbod ask` section with `-t` inference, `-i`, `--revise/--withdraw/--priority` and the retired-positional note. Fix cross-references and the "See also" pointer.
**Deliverables**: `skills/umbod/scripts/umbod/docs/cli.md` (§questions rewritten, §answer added, §ask extended).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --release && for v in questions answer ask; do ./target/release/umbod $v --help >/dev/null || exit 1; done && ! grep -q '### `umbod questions --answer`' docs/cli.md` (expected: PASS)
**Commit**: `docs(umbod-cli): read-only questions, answer verb, ask CRUD`

## Step 2: Realign SKILL.md and the reference docs
**Goal**: Every agent-facing and PI-facing reference reflects the new grammar and the CRUD lifecycle.
**Implementation Logic**:
Replace positional `umbod ask <topic> "..."` with `umbod ask -t <topic> "..."` across `SKILL.md`, `references/cycle-protocol.md`, `references/honesty-contract.md` §6, `references/umbod-patterns.md` §2. Add the agent self-correction path (`ask --revise`/`--withdraw`, open-only) and the PI counterpart (`umbod answer`). In `references/folder-spec.md` §6: document the `*dismissed:*` tombstone line + strikethrough in the QUESTIONS.md format, and correct the "LLM never edits an existing question" claim to name the `--revise`/`--withdraw` carve-out. Split the `umbod-patterns.md` CLI table row so `questions` (read) and `answer` (write) are distinct.
**Deliverables**: `skills/umbod/SKILL.md`, `skills/umbod/references/{cycle-protocol,honesty-contract,umbod-patterns,folder-spec}.md`.
**Consistency Checks**: `cd /Users/hacker/Documents/explore/async_work_style/.claude/worktrees/sleepy-visvesvaraya-64176d && ! grep -rEq 'umbod ask [a-z_-]+ "' skills/umbod/SKILL.md skills/umbod/references/cycle-protocol.md skills/umbod/references/honesty-contract.md skills/umbod/references/umbod-patterns.md && grep -q '\*dismissed:' skills/umbod/references/folder-spec.md` (expected: PASS)
**Commit**: `docs(umbod-skill): realign skill and references to questions CRUD`
