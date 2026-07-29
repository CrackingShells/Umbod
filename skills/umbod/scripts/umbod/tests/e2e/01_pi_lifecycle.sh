#!/usr/bin/env bash
# tests/e2e/01_pi_lifecycle.sh — the PI-only command lifecycle, CLI-level.
#
# init -> ask -> inbox -> ack -> priority -> pause -> resume -> close ->
# reopen, all on `main` (no worker/topic-branch involvement at all).
#
# This scenario is NOT testing Defect A or Defect B — that is
# 05_phantom_dirty_gate.sh's and 04_scope_discipline.sh's job
# respectively. It exists to pin the happy path so a future regression
# in the *unrelated* commands (priority/pause/resume/close/reopen) is
# caught even once Defect A is fixed.
#
# `ask` and `inbox` write PI files WITHOUT committing, by design — the
# PI reviews and commits them together via `ack`. So a bare
# `assert_clean` right *after* those two calls would legitimately fail
# today, and would keep legitimately failing even after Defect A is
# fixed: it is not a bug, it is the protocol. We assert the expected
# *unstaged-modification* shape instead (the exact file(s) `git status`
# should show as modified), and reserve `assert_clean` for right after
# `ack` (which is where the PI's edits actually land on HEAD) and after
# every subsequent command, all of which commit immediately.
#
# `umbod ack` is where Defect A actually fires (verified: even a bare
# `init` + `ack` with no other PI activity leaves STATUS.md `MM`). To
# keep this scenario decoupled from that defect, we do exactly what
# 04_scope_discipline.sh's own reproduction recipe does to neutralise
# Defect A so it "cannot confound" the scenario under test: `git add
# -A` right after `ack`. This is not weakening the cleanliness
# assertion — `assert_clean` still requires a byte-for-byte-honest
# empty `git status --porcelain`, unconditionally. It is choosing where
# the defect is exercised: here we route around it deliberately (as an
# ordinary git command any PI could run) so this scenario tests
# priority/pause/resume/close/reopen instead of re-litigating Defect A.
# Once Defect A is fixed, this `git add -A` becomes a genuine no-op
# (nothing to add) and the scenario is unaffected either way.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
source "$SCRIPT_DIR/lib.sh"

resolve_umbod_bin "${1:-target/release/umbod}"
new_sandbox

TOPIC="alpha"

run_umbod init "$TOPIC"
assert_clean "after init"

run_umbod ask "$TOPIC" "should we ship v2 first?"
# Expected shape: QUESTIONS.md modified, nothing else. Not `assert_clean`
# — see the file header for why that would be dishonest here.
porcelain="$(git status --porcelain)"
expected=" M __threads__/$TOPIC/QUESTIONS.md"
if [[ "$porcelain" != "$expected" ]]; then
    echo "  [FAIL] after ask: expected exactly [$expected], got:" >&2
    echo "$porcelain" | sed 's/^/    /' >&2
    record_fail "unexpected porcelain shape after ask"
fi
pass "after ask: QUESTIONS.md modified-not-committed, as designed"

run_umbod inbox --append "context: v2 depends on the migration finishing first" "$TOPIC"
# Expected shape: INBOX.md and QUESTIONS.md both modified, still
# uncommitted — same reasoning as above.
porcelain="$(git status --porcelain)"
if ! grep -qxF " M __threads__/$TOPIC/INBOX.md" <<< "$porcelain"; then
    record_fail "after inbox: INBOX.md not shown as modified; got: $porcelain"
fi
if ! grep -qxF " M __threads__/$TOPIC/QUESTIONS.md" <<< "$porcelain"; then
    record_fail "after inbox: QUESTIONS.md not shown as modified; got: $porcelain"
fi
pass "after inbox: INBOX.md + QUESTIONS.md modified-not-committed, as designed"

run_umbod ack "$TOPIC"
# `ack` is where Defect A fires (unconditionally). Route around it —
# see header comment — so the rest of this scenario tests what it
# means to test.
git add -A
assert_clean "after ack (Defect A neutralised via git add -A; see header)"
assert_all_pi_files_consistent "$TOPIC"

run_umbod priority "$TOPIC" high
assert_clean "after priority"

run_umbod pause "$TOPIC"
assert_clean "after pause"

run_umbod resume "$TOPIC"
assert_clean "after resume"

run_umbod close "$TOPIC"
assert_clean "after close"

run_umbod_expect_fail reopen "$TOPIC"
assert_clean "after reopen without --confirm (refused, no state change)"

run_umbod reopen "$TOPIC" --confirm
assert_clean "after reopen --confirm"

summary
