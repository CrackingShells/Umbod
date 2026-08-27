# `umbod repair --confirm` reports a fix it does not apply — Observation (v0)

Date: 2026-08-27

---
type: observation
topic: umbod-cli
spotted-during: adversarial verification of the docs leaf in the v0.9.2 exit-code campaign, while probing whether `repair` returns E_SCHEMA on malformed frontmatter
date: 2026-08-27
domain: code
confidence: confirmed
urgency: medium
status: open
deferred-because: a functional write-path bug, unrelated to v0.9.2's exit-code contract work; folding it into a docs release would have mixed a behavioural fix into a documentation change with no test of its own
---

## What Was Noticed

`umbod repair <topic> --confirm`, run against a `STATUS.md` with **no YAML frontmatter at
all**, reports success and exits 0 — printing `fixed: status-frontmatter-schema` — while
leaving the file **byte-for-byte unchanged**.

So the command claims to have repaired something it did not touch. The exit code is 0, the
output says "fixed", and a caller has no way to tell from either that nothing happened.

## Context

Found while verifying an unrelated documentation claim. The v0.9.2 campaign had just
established that malformed `STATUS.md` frontmatter yields `E_SCHEMA`/2 from sixteen
commands, and the docs leaf needed to know why `repair` and `validate` are the two
exceptions. The intended answer — both treat malformed frontmatter as a *reportable
violation* rather than a read failure — is correct, and `validate` behaves accordingly
(exit 1). Probing `repair`'s side of that exception surfaced this instead.

This is the more dangerous half of the same design: `validate` only reports, so a
no-op is harmless. `repair --confirm` is a **write** path, and a write path that reports
success without writing is a silent failure in the strict sense — the operator's next
action is taken on a false belief.

## Evidence

- `umbod repair <topic> --confirm` on a `STATUS.md` containing no `---` fence: stdout
  reports `fixed: status-frontmatter-schema`, exit code 0, file unchanged.
- `umbod validate` on the same fixture correctly exits 1 and reports the violation.
- `umbod repair <topic>` without `--confirm` (dry-run) exits 0, which is correct and
  documented.
- Adjacent, likely relevant: `repair.rs` carries two self-labelled internal invariants
  ("not auto-creatable", "code reached apply_repair; planner should have filtered it"),
  which suggests the planner/apply split already has a known seam where the two can
  disagree about what is repairable.

## Hand-off Questions

- Is "no frontmatter at all" simply outside the repair planner's scope, with the bug being
  only that it is *reported* as fixed? If so the fix is in the reporting path, not the
  repair logic, and is small.
- Or is it in scope and the apply step silently fails? That is the worse case and would
  merit checking whether other repair codes share it.
- Should `repair --confirm` verify its own writes before reporting success? A post-write
  re-read would turn this whole class of defect from silent into loud, and `validate`'s
  machinery is already available to do it.
- Does any test assert that `repair --confirm` actually mutates the file? The v0.9.2
  campaign found `repair`'s exit codes tested but not its write effects.

## Scope Boundary

This report does not authorize changing `repair`'s exit-code contract. `docs/cli.md` was
corrected in v0.9.2 to state that "nothing to repair" and "violation outside repair scope"
both exit 0 by design, and that remains accurate. The defect is the false "fixed" report,
not the exit code.
