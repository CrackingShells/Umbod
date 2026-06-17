# Docs alignment (A1)

**Goal**: Align every PI-working-branch mention of `main` across the skill docs to reference `wkas.pi.branch` configurability, completing the targeted `docs_update` pass.
**Pre-conditions**:
- [ ] `docs_update` done — the `cli.md` "PI working branch" section exists and defines the term
**Success Gates**:
- ⬜ No bare `main` remains in *contract/behavior prose* (gate requirements, merge directions, where PI files live, exit-code-7 bullets) across the five in-scope files; each now says "the PI working branch" (with a `wkas.pi.branch` cross-ref where it aids the reader) `[static]`
- ⬜ Literal example transcripts, the `gitGraph` diagram, and concrete commit-message examples are left as concrete default-config instances `[static]`
- ⬜ `references/honesty-contract.md` and `references/verifier-mandate.md` are UNTOUCHED (their "main" = "main agent/thread", not the branch) `[static]`
**References**: [R-A1 gap analysis](../../../../__reports__/wkas-pi-branch-config/A1-docs-alignment-gap.md) — scope, in/out-of-scope file list, editorial rule

Editorial rule (applies to all steps): where `main` denotes the PI working branch in PROSE, replace with "the PI working branch"; on the first occurrence in a section/file qualify it once with "(default `main`; configurable via `wkas.pi.branch`)" or "(see `wkas.pi.branch`)", then use the bare term — do NOT repeat the full parenthetical on every line. Exit-code bullets: "invoked off `main`" → "invoked off the PI working branch". Do NOT rewrite literal CLI-output transcripts, the gitGraph mermaid, or `feat(<slug>): scaffold topic`-style commit examples — those are concrete default-config instances. Never touch "main agent"/"main thread" wording.

## Step 1: align cli.md
**Goal**: Align all PI-branch prose in the PI-facing command reference.
**Implementation Logic**:
In `scripts/wkas/docs/cli.md`, apply the editorial rule to the remaining bare-`main` PI-branch prose: the per-command Behavior sections and exit-code-7 bullets for `priority`, `ack`, `repair`, `questions` (and any not already softened); the `close` quick-ref row and Behavior; the `init` narrative ("on `main`, commits them on `main`, creates `topic/<slug>` from `main`"); and the begin/finish-cycle sync narrative ("merges `main into topic`", "`topic back to main`", conflict-recovery "resolve on `main`"). Leave the literal example-output transcripts (indented blocks showing `... on main` / `off main` / `into main`) and `feat(<slug>): scaffold topic` commit examples as concrete default instances.
**Deliverables**: `scripts/wkas/docs/cli.md` (aligned Behavior/exit-code prose for `priority`, `ack`, `repair`, `questions`, `close`, `init`, and the begin/finish-cycle narrative)
**Consistency Checks**: `grep -nE '\bmain\b' scripts/wkas/docs/cli.md` (expected: PASS)
**Commit**: `docs(wkas-pi-branch-config): align cli.md main mentions with wkas.pi.branch`

## Step 2: align git-discipline.md
**Goal**: Align the remaining PI-branch prose in the git-discipline reference.
**Implementation Logic**:
In `references/git-discipline.md`, apply the editorial rule to the ~28 remaining bare-`main` PI-branch mentions beyond the branch-roles table and §4b (already done): the §1/§2 prose, the close/merge descriptions, the cycle-sync narrative, and any "on `main`" gate language. LEAVE the `gitGraph` mermaid diagram branch labels (`main`, `checkout main`, etc.) as a concrete default-config diagram — diagrams can't be parameterized cleanly; instead ensure the surrounding prose notes the branch is the configurable PI working branch (the table already does).
**Deliverables**: `references/git-discipline.md` (aligned prose; gitGraph diagram left as concrete default)
**Consistency Checks**: `grep -nE '\bmain\b' references/git-discipline.md` (expected: PASS)
**Commit**: `docs(wkas-pi-branch-config): align git-discipline.md main mentions with wkas.pi.branch`

## Step 3: align folder-spec, wkas-patterns, cycle-protocol
**Goal**: Align the remaining smaller reference docs.
**Implementation Logic**:
Apply the editorial rule to the PI-branch mentions in: `references/folder-spec.md` (l.55-92 — "PI files live on `main`", "committed on `main`", "PI edits on `main`", inherited by `topic/<slug>`); `references/wkas-patterns.md` (l.254 init cuts `topic/<slug>` from `main`; l.258 close merges into `main`); `references/cycle-protocol.md` (l.188 close merges into `main`). Phrase each as "the PI working branch (default `main`)" on first use, then the bare term. Do NOT touch `honesty-contract.md` or `verifier-mandate.md`.
**Deliverables**: `references/folder-spec.md`, `references/wkas-patterns.md`, `references/cycle-protocol.md` (aligned PI-branch prose)
**Consistency Checks**: `grep -nE '\bmain\b' references/folder-spec.md references/wkas-patterns.md references/cycle-protocol.md` (expected: PASS)
**Commit**: `docs(wkas-pi-branch-config): align reference docs main mentions with wkas.pi.branch`
