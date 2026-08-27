# docs/cli.md exit-code claims not matched by current behavior — Notice (v0)

Date: 2026-08-26

---
type: notice
title: Correct docs/cli.md's inaccurate exit-code claims
tag: gap
effort: M
reversibility: easy (prose-only, regenerated via regen_docs)
evidence: verified
spotted-during: live build-and-probe cross-check of every docs/cli.md Exit-codes claim against the real binary (companion observation 04-untyped_error_exit_codes_observation_v0.md)
date: 2026-08-26
status: accepted — resolved in v0.9.2
---

## TL;DR
- 13 `docs/cli.md` claims don't match real behavior — for reasons distinct from the 36 code bugs.
- Some describe removed/never-built features; others document a by-design silent no-op as if it were a refusal.
- Two claims (`E_CONFLICT` for `inbox`/`inbox-ack`) describe races that can't occur with the current locking/ID design at all.

## Context
The same live-probing sweep that confirmed the 36 untyped-error sites also tested every OTHER exit-code claim in `docs/cli.md` end to end. These 13 are not fixable by the "wrap the error in a `UmbodError`" pattern — the underlying feature is absent, the behavior is intentional-but-mis-documented, or the claimed failure mode is architecturally impossible as implemented. Mixing these into the code-bug campaign would misdirect a fix.

## Scope Delta
- **Removed/never-built features (4)**: `init`'s "reserved slug" check (no such logic exists anywhere); `begin-cycle`'s hard-question hard-block (no code references questions at all in that module); `begin-cycle`'s topic-state-eligibility gate (only the `PiReviewed→Active` consume step exists); `finish-cycle`'s `E_CONCURRENT` drift detection (deliberately removed — the module's own doc comment says so)
- **By-design silent no-ops documented as refusals (5)**: `validate --fix` without `--confirm` exits 0 (dry-run print), not `E_REFUSED`; `repair`'s "nothing to repair" and "violation outside scope" both exit 0, not `E_REFUSED`; `abort-cycle`'s "no unsealed cycle" exits 0, not `E_NOTFOUND`; `search-reports --topic <nonexistent>` exits 0 with "no matches," not `E_NOTFOUND`
- **Clap-level validation mismatch (2)**: `priority`'s invalid `<LEVEL>` and `finish-cycle`'s invalid `--outcome` both short-circuit as clap usage errors (exit 2) before ever reaching `UmbodError` machinery — doc claims `E_ARGUMENT`
- **Architecturally impossible as implemented (2)**: `inbox`'s and `inbox-ack`'s `E_CONFLICT` claims — `inbox` uses a *blocking* file lock (a racing writer waits, never gets rejected) and `inbox-ack`'s `--items` are content-hash IDs with no mechanism to distinguish "never existed" from "changed since"

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | Doc becomes a truthful contract again; a user hitting one of these 13 scenarios gets an accurate expectation instead of a documented code that never fires | No effort spent now; these are all low-traffic edge cases surfaced by deliberate adversarial probing, not user complaints |
| **Cost** | Requires a judgment call per item (correct the prose vs. decide whether to actually build the missing feature) before any edit — this isn't a mechanical regen | Doc keeps describing removed features and impossible races as if they were live contracts; the next person to hit one of these will be confused by documentation that was already known to be wrong |

## If Accepted — Next Step
Open a dedicated docs-only thread: for each of the 13, decide correct-the-prose vs. build-the-missing-feature (the 4 removed/never-built ones in particular deserve a explicit decision, not just a doc edit), then run `cargo run --example regen_docs -- --write`/`--check` to verify.

## If Declined — Next Step
Archive this notice; the 13 mismatches stay latent and undocumented-as-known until someone else re-discovers them.
