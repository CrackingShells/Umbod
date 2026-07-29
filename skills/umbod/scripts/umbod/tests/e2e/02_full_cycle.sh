#!/usr/bin/env bash
# tests/e2e/02_full_cycle.sh — one full PI + worker cycle, CLI-level.
#
# init -> ack (PI) -> [worker checks out topic/<slug>] -> begin-cycle ->
# edit WORKLOG -> finish-cycle -> ack (PI). inbox-ack is included: an
# INBOX entry is populated before the first ack so there is a real
# entry for the worker to acknowledge mid-cycle.
#
# One thing this scenario deliberately does that is NOT a workaround,
# explained in full in 01_pi_lifecycle.sh's header (same reasoning, not
# repeated at length here): an explicit `git checkout topic/<slug>`
# before `begin-cycle`, standing in for the worker session.
# `tests/precommit_e2e.rs`'s own `setup_initialised` fixture does the
# identical checkout with an identical comment: "the runtime emulates
# this checkout step before spawning a cycle agent." A worker session's
# HEAD starts on `topic/<slug>`, never on `main`; PI and worker are
# different sessions, and `begin-cycle` is never invoked from `main` in
# production. This checkout is realistic, not evasive.
#
# `ack`'s commit step used to leave the on-disk git index holding each
# PI file's pre-commit blob (Defect A), so `assert_clean` right after
# `ack` below used to require a `git add -A` to neutralise it.
# `ack_fix.md` fixed this by routing `ack`'s commit step through
# `git_ops::commit_scoped`, which refreshes the on-disk index after
# committing, so that workaround is gone. Defect A's dedicated
# reproduction is 05_phantom_dirty_gate.sh.
#
# No manual `git commit` occurs anywhere in this scenario (the WORKLOG
# edit is a plain file write; `finish-cycle` commits it via libgit2),
# so the pre-commit hook installed by `umbod init` never fires here —
# see lib.sh's header for the general reasoning.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
source "$SCRIPT_DIR/lib.sh"

resolve_umbod_bin "${1:-target/release/umbod}"
new_sandbox

TOPIC="alpha"

run_umbod init "$TOPIC"
assert_clean "after init"

run_umbod inbox --append "please prioritise the migration path" "$TOPIC"
run_umbod ack "$TOPIC"
assert_clean "after PI ack #1"
assert_all_pi_files_consistent "$TOPIC"

# --- worker session -------------------------------------------------------

git checkout "topic/$TOPIC"
assert_clean "after worker checks out topic/$TOPIC"

run_umbod begin-cycle "$TOPIC"
assert_clean "after begin-cycle"

# Acknowledge the INBOX entry the PI left, using the real id `umbod
# show --json` reports (a lowercase 64-char SHA-256 hex digest of the
# entry's normalised text — inbox-ack's own --help documents this).
# NOTE: `run_umbod` sets $UMBOD_STDOUT as a side effect in THIS shell;
# it must be called as a plain statement, not inside `$(...)`, because
# a command substitution runs in a subshell and any variable it sets
# is invisible once the subshell exits.
run_umbod show "$TOPIC" --json
INBOX_ID="$(printf '%s' "$UMBOD_STDOUT" | grep -o '"id": *"[0-9a-f]\{64\}"' | head -1 | grep -o '[0-9a-f]\{64\}')"
if [[ -z "$INBOX_ID" ]]; then
    record_fail "could not extract an inbox item id from 'umbod show --json'"
fi
run_umbod inbox-ack "$TOPIC" --items "$INBOX_ID"
assert_clean "after inbox-ack"

WORKLOG="__threads__/$TOPIC/cycles/cycle-000/WORKLOG.md"
if [[ ! -e "$WORKLOG" ]]; then
    record_fail "expected WORKLOG at $WORKLOG after begin-cycle"
fi
# `begin-cycle`'s WORKLOG template is written read-only (0444) per the
# protocol; `chmod u+w` defensively before appending regardless of the
# mode we actually observe, since `finish-cycle` refuses an unauthored
# (still-template) WORKLOG either way.
chmod u+w "$WORKLOG"
printf '\n- investigated the migration path, wrote the fix\n' >> "$WORKLOG"

run_umbod finish-cycle "$TOPIC" --outcome open --next-decision "PI to review cycle-000"
assert_clean "after finish-cycle"

# finish-cycle realigns HEAD back to main for the PI.
current_branch="$(git rev-parse --abbrev-ref HEAD)"
if [[ "$current_branch" != "main" ]]; then
    record_fail "expected HEAD back on main after finish-cycle, got: $current_branch"
fi

# --- PI session, again -----------------------------------------------------

run_umbod ack "$TOPIC"
assert_clean "after PI ack #2"
assert_all_pi_files_consistent "$TOPIC"

summary
