#!/usr/bin/env bash
# tests/e2e/05_phantom_dirty_gate.sh — Defect A, authored to FAIL today.
#
# This is the PI's reported symptom, executed directly: `umbod ack`
# commits correctly, but leaves the on-disk git index holding each PI
# file's PRE-commit blob, so `git status` reports `MM` on files whose
# worktree is byte-identical to the new HEAD. When the PI's session is
# still on `main` (its natural resting branch — the PI never has a
# reason to be on `topic/<slug>`) and the next `begin-cycle` needs to
# switch HEAD onto `topic/<slug>`, `checkout_branch`'s dirty-tree gate
# fires on that phantom dirt and refuses the switch outright, even
# though the working tree is not really dirty at all.
#
# QUESTIONS.md and INBOX.md are populated (via `ask` / `inbox`) BEFORE
# the `ack`, per the verified reproduction: a bare `init` + `ack` only
# shows the defect on STATUS.md (STATUS.md's state flip happens inside
# every `ack`, unconditionally); populating the other two PI files
# first is what makes the defect visible across all three files `ack`
# touches in one commit.
#
# Unlike 01/02/03, this scenario deliberately does NOT run `git add -A`
# after `ack` — the whole point here is to observe the defect, not
# route around it.
#
# EXPECTED RESULT: this scenario FAILS at `assert_clean "after ack"`,
# with the three-hash triple showing index != HEAD, worktree == HEAD
# (the phantom-stale-index shape, printed automatically by
# `assert_clean`'s failure path — see lib.sh's
# `_print_three_hash_diagnostic`). The `run_umbod begin-cycle` call
# below is UNREACHABLE today because `assert_clean` fails first and
# exits; it encodes the second half of the symptom ("the next
# begin-cycle is not refused") so that once Defect A is fixed and
# `assert_clean` passes, execution continues straight into proving
# `begin-cycle` is no longer refused either — no edit required here.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
source "$SCRIPT_DIR/lib.sh"

resolve_umbod_bin "${1:-target/release/umbod}"
new_sandbox

TOPIC="alpha"

run_umbod init "$TOPIC"
run_umbod ask -t "$TOPIC" "is this cycle blocked on the migration?"
run_umbod inbox --append "context for the worker: check the migration status first" "$TOPIC"
run_umbod ack "$TOPIC"

# --- the assertion this scenario exists to make -----------------------
# Expected to FAIL today, showing the three-hash triple for whichever
# PI file `git status --porcelain` names first (STATUS.md always
# qualifies; INBOX.md and QUESTIONS.md do too, since both were
# populated above): index != HEAD, HEAD == worktree.
assert_clean "after ack (Defect A: PI's session stays on main)"

# Unreachable today — assert_clean above exits first. Once Defect A is
# fixed, the PI stays on `main` exactly as here, and the very next
# `begin-cycle` (from a worker session) must NOT be refused by phantom
# dirt it never actually created.
run_umbod begin-cycle "$TOPIC"
assert_clean "after begin-cycle"

summary
