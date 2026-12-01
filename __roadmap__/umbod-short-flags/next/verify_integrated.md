# Verify Integrated

**Goal**: One adversarial verifier attacks the integrated branch and returns findings with reproductions, not an all-clear.
**Pre-conditions**:
- [ ] `short_flags_and_guard` and `docs_sync` merged `--no-ff` into the integration branch, coordinator's integration review done
**Success Gates**:
- ⬜ A findings list where every item has a reproduction (command, observed vs expected), or, per attack, what was run and why it failed to break the change [behavioral]
- ⬜ Every CONFIRMED finding is fixed on the integration branch or recorded under campaign Gotchas as accepted, with the coordinator's rationale [static]
- ⬜ Campaign Success Gates all pass on the integrated HEAD [run]
**References**: [Campaign Gotchas](../README.md) — the locked table checked for fidelity; [short_flags_and_guard](../short_flags_and_guard.md), [docs_sync](../docs_sync.md)

## Step 1: Adversarial review of the short flags
**Goal**: Find what is wrong, assuming something is.
**Implementation Logic**:
Dispatch ONE read-only verifier (Sonnet 5) against the integration worktree (no `isolation: "worktree"`, which bases from `main`). Git guardrail: no `stash`, `checkout`, `restore`, `reset`, `merge`, `rebase`, `commit`; mutations go in a scratch copy of the crate under the verifier's own temp dir, deleted on finish. Attacks:
(a) Guard vacuous or blind: does it see propagated globals (inject a second long name on `-p` in one subcommand), nested subcommands, and both assertions? Is any expected value copied from the code?
(b) Fidelity: every letter vs the locked table, case pairs `a`/`A`, `c`/`C`, `f`/`F`; no excluded argument gained a short; `-V`/`-h` intact.
(c) Behaviour at the edges clap leaves to us: `-a` with a value starting with `-`, `-c0`, clustered booleans (`questions -f -s all` vs `-fs all`), `-p` on `project`/`discover` (global ignored there), `-F json` vs `--json`.
(d) Docs prose vs `umbod <cmd> --help`, and any help/long_about still listing stale flags.
(e) Drift: `regen_docs --check`, no Cargo.toml/CHANGELOG change, no file reformatted beyond the edited lines.
Instruct: "Assume something is wrong and find it. An all-clear without having genuinely run each attack is a failed review."
**Deliverables**: none in-repo — a verifier report; accepted-risk notes appended to campaign Gotchas
**Consistency Checks**: `! cargo test --no-fail-fast 2>&1 | grep -q "test result: FAILED"` (expected: PASS)
**Commit**: `rdm(umbod-short-flags): record integrated verification outcome`
