#!/usr/bin/env bash
# tests/e2e/04_scope_discipline.sh — Defect B, authored to FAIL today.
#
# `begin_cycle`'s commit builds its tree from the LIVE on-disk index
# (`index.write_tree()`), not from the specific paths it means to
# commit — so any unrelated file a PI/worker `git add`-ed but never
# named to `umbod` gets swept into the protocol commit's tree too.
#
# Reachability condition (this is the part that produces a FALSE
# NEGATIVE if skipped): the leak only happens when `begin-cycle`
# reaches its own commit logic WITHOUT going through
# `checkout_branch`'s dirty-tree gate first. `checkout_branch`
# (git_ops.rs ~line 186) no-ops and returns immediately when HEAD is
# ALREADY on the target branch — BEFORE it ever reaches its own
# dirty-tree gate (~line 190). So the gate that would otherwise refuse
# a dirty checkout only fires when HEAD needs to actually MOVE onto
# `topic/<slug>`; once HEAD is already there, `begin-cycle` proceeds
# straight into its commit with whatever the live index happens to
# hold — including `draft.md`, staged here but never mentioned to
# `umbod` at all.
#
# `git add -A` after `ack` discharges Defect A (the phantom-dirty
# index) so it cannot confound THIS reproduction: without it, the
# freshly-staged `draft.md` would be commingled with ack's OWN stale
# index residue, and a failure here could be misread as Defect A
# rather than the distinct scope-discipline leak this scenario exists
# to prove. Defect A has its own dedicated reproduction in
# 05_phantom_dirty_gate.sh.
#
# `git checkout topic/<slug>` then `git merge main -m sync` is always a
# FAST-FORWARD by construction here (topic/<slug> is strictly behind
# main — it was branched at scaffold time and `main` has since
# advanced via `ack`), so git creates no merge commit and the
# pre-commit hook never fires; see lib.sh's header for why no scenario
# in this harness needs the hook PATH-shim treatment.
#
# EXPECTED RESULT: this scenario FAILS. `assert_not_in_tree` below
# finds `draft.md` INSIDE the `begin-cycle` commit's tree and reports
# it — that failure IS the campaign's entry evidence for Defect B. Once
# `begin_cycle_scope_discipline.md`'s fix lands, `draft.md` will stay
# out of the tree and remain staged with its blob unchanged, and this
# scenario turns green on its own — no edit required here.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
source "$SCRIPT_DIR/lib.sh"

resolve_umbod_bin "${1:-target/release/umbod}"
new_sandbox

TOPIC="alpha"

run_umbod init "$TOPIC"
run_umbod ack "$TOPIC"
git add -A  # discharge Defect A so it cannot confound this scenario

git checkout "topic/$TOPIC"
git merge main -m sync
assert_clean "after fast-forward merge (no commit created, hook never fires)"

DRAFT_CONTENT="scratch"
printf '%s\n' "$DRAFT_CONTENT" > draft.md
git add draft.md
DRAFT_BLOB="$(git hash-object draft.md)"
assert_staged draft.md "$DRAFT_BLOB"

run_umbod begin-cycle "$TOPIC"

# --- the assertion this scenario exists to make -----------------------
# This is expected to FAIL today: draft.md ends up INSIDE the
# begin-cycle commit's tree, because that commit was built from the
# whole live index rather than the four named PI paths.
assert_not_in_tree HEAD draft.md

# Unreachable today (assert_not_in_tree above exits first). Once the
# fix lands this is what should hold instead: draft.md survives,
# UNCOMMITTED, still staged with its original blob.
assert_staged draft.md "$DRAFT_BLOB"

summary
