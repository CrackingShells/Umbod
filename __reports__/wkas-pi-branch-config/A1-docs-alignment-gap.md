# Gap Analysis: wkas-pi-branch-config — incomplete doc alignment of `main` mentions

## Problem Statement
The `docs_update` leaf documented `wkas.pi.branch` in a dedicated `cli.md`
section and softened the highest-visibility "must run on `main`" lines, but
deliberately stopped short of a full sweep ("targeted edits, not a sweep").
As a result, many prose mentions of `main` that actually denote *the PI working
branch* still read as the literal `main`, contradicting the new section that
declares the branch configurable. The PI asked that all such mentions reference
the `wkas.pi.branch` configurability.

## Evidence
Post-`docs_update` survey of `main` mentions in the skill docs (branch sense,
not "main agent/thread"):
- `scripts/wkas/docs/cli.md`: gate phrasings + exit-code-7 bullets still bare —
  `priority` (l.384), `ack` (l.649,655), `repair` (l.683), `questions`
  (l.740,775), and the `init`/`close`/cycle-merge narrative (l.190,228-238,
  898-922,965-1010).
- `references/git-discipline.md`: ~28 prose mentions beyond the table/§4b already
  done.
- `references/folder-spec.md` (l.55-92): "PI files live on `main`" — all PI-branch.
- `references/wkas-patterns.md` (l.254,258), `references/cycle-protocol.md` (l.188):
  init/close branch contract.

Out of scope (verified): `references/honesty-contract.md` and
`references/verifier-mandate.md` — every "main" there is "the main agent/thread",
not the git branch. `SKILL.md` already aligned.

## Root Cause
The original `docs_update` leaf scoped itself to targeted, high-visibility edits
to avoid a noisy mass-replace. That was the right call for the implementation
campaign, but it leaves the reference docs internally inconsistent now that the
feature has shipped. The remaining mentions were a known, deferred remainder —
not an oversight in the code.

## Impact Assessment
- Scope: documentation only (5 markdown files). No code, no tests, no behavior.
- Dependencies: none — the feature is implemented, tested, and verified.
- Risk: low. The only risk is over-editing — rewriting literal example
  transcripts or the gitGraph diagram (concrete default-config instances) rather
  than contract prose. Mitigation: edit contract/behavior prose; leave literal
  sample output as concrete default-config examples.

## Proposed Solution
A single amendment leaf `docs_alignment.md` under `wiring/integration/` that
aligns every PI-working-branch mention across the five in-scope files: replace
bare `main` with "the PI working branch" (cross-referencing `wkas.pi.branch`
where it aids the reader, without bloating every line), and update exit-code
bullets ("invoked off `main`" → "off the PI working branch"). Leave literal
example transcripts and the gitGraph diagram as concrete default examples.

## Recommendations
1. Execute as amendment A1 — disjoint files, delegate per-file in parallel.
2. Verify with a consistency second-reader: after the sweep, no bare
   PI-branch `main` remains in contract prose, and the out-of-scope "main agent"
   mentions are untouched.
3. Future: when adding new PI commands, write gate language as "PI working
   branch" from the start.
