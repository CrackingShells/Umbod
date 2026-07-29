#!/usr/bin/env bash
# tests/e2e/03_multi_cycle.sh — three consecutive full cycles, CLI-level.
#
# Same PI+worker shape as 02_full_cycle.sh, repeated three times in the
# SAME sandbox/repo. This is the scenario that would catch "phantom
# dirt blocks the next cycle" if we did not neutralise Defect A: without
# the `git add -A` after each `ack` (see 01_pi_lifecycle.sh's header for
# why that is not a weakened assertion), the second cycle's `begin-cycle`
# would be refused outright — that refusal, on the natural post-ack
# state (HEAD on `main`, index still holding cycle N's stale PI-file
# blobs), is exactly 05_phantom_dirty_gate.sh's reproduction. Here we
# assert the opposite invariant on purpose: with the defect routed
# around, no command is EVER refused across three consecutive cycles,
# and the repo is clean at every boundary.
#
# inbox-ack is intentionally NOT repeated here (02_full_cycle.sh already
# covers that path); each cycle here only appends to INBOX before its
# ack so INBOX consistency is still exercised across every boundary.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
source "$SCRIPT_DIR/lib.sh"

resolve_umbod_bin "${1:-target/release/umbod}"
new_sandbox

TOPIC="alpha"

run_umbod init "$TOPIC"
assert_clean "after init"

run_umbod ack "$TOPIC"
git add -A  # neutralise Defect A — see 01_pi_lifecycle.sh header
assert_clean "after initial PI ack"

for n in 0 1 2; do
    cycle_dir="__threads__/$TOPIC/cycles/cycle-00$n"

    git checkout "topic/$TOPIC"
    assert_clean "cycle $n: after worker checks out topic/$TOPIC"

    run_umbod begin-cycle "$TOPIC"
    assert_clean "cycle $n: after begin-cycle"

    worklog="$cycle_dir/WORKLOG.md"
    if [[ ! -e "$worklog" ]]; then
        record_fail "cycle $n: expected WORKLOG at $worklog after begin-cycle"
    fi
    chmod u+w "$worklog"
    printf '\n- cycle %d work item\n' "$n" >> "$worklog"

    run_umbod finish-cycle "$TOPIC" --outcome open --next-decision "continue to cycle $((n + 1))"
    assert_clean "cycle $n: after finish-cycle"

    current_branch="$(git rev-parse --abbrev-ref HEAD)"
    if [[ "$current_branch" != "main" ]]; then
        record_fail "cycle $n: expected HEAD back on main after finish-cycle, got: $current_branch"
    fi

    run_umbod inbox --append "cycle $n done, please review" "$TOPIC"

    run_umbod ack "$TOPIC"
    git add -A  # neutralise Defect A — see 01_pi_lifecycle.sh header
    assert_clean "cycle $n: after PI ack"
    assert_all_pi_files_consistent "$TOPIC"
done

# The FSM must have advanced through three real cycles, not silently
# no-op'd — cycle-000, cycle-001, cycle-002 must all exist and be
# distinct directories on disk.
for n in 0 1 2; do
    if [[ ! -d "__threads__/$TOPIC/cycles/cycle-00$n" ]]; then
        record_fail "expected __threads__/$TOPIC/cycles/cycle-00$n to exist after 3 cycles"
    fi
    pass "cycle-00$n directory exists"
done

summary
