#!/usr/bin/env bash
# tests/e2e/06_questions_answer_dismiss.sh — PI+agent answer/dismiss/clear
# session, crossing the PI-on-main / agent-on-topic-branch process boundary.
#
# init -> ask (PI, main) -> ack -> [agent checks out topic/<slug>] ->
# begin-cycle -> ask --revise (agent, mid-cycle) -> manual commit of the
# revise -> author WORKLOG -> finish-cycle -> [PI, back on main] ->
# answer (partial-topic pattern, open -> answered) -> answer --dismiss
# (auto-filled reason) -> answer --clear (dismissed -> answered, NOT open)
# -> ack -> clean.
#
# This is the one scenario in the harness that exercises `umbod answer`
# and `umbod ask --revise` across the same PI/agent boundary 02_full_cycle.sh
# exercises for begin-cycle/finish-cycle: 923 in-process tests hold a warm
# `Repository`/index and can never observe a mutation that only a fresh
# `umbod` process, on the correct branch, would see (or refuse to see).
#
# Branch-alignment facts this scenario depends on (verified against the
# real binary, not inferred from docs):
#   - `umbod ask` (create/revise/withdraw) has NO branch gate: `-t` is
#     honoured from whatever branch HEAD is on, and when `-t` is omitted
#     it infers the topic from a `topic/<slug>` HEAD. Unlike `answer`, it
#     never calls `assert_head_on_working_branch`.
#   - `umbod answer` DOES gate on `assert_head_on_working_branch` — it
#     must run with HEAD on the PI working branch (`main`).
#   - `umbod finish-cycle` requires HEAD on `topic/<slug>` (same gate,
#     opposite branch) AND its own L3 honesty-contract gate
#     (`assert_clean_working_tree`) refuses on ANY uncommitted file other
#     than the active cycle's own `WORKLOG.md`. `ask`/`answer` write
#     `QUESTIONS.md` WITHOUT committing (the PI/agent commits via
#     `ack`/a manual commit, by design — see 01_pi_lifecycle.sh's header)
#     — so an agent-side `ask --revise` mid-cycle leaves `QUESTIONS.md`
#     dirty, and `finish-cycle` refuses until that dirt is committed.
#     Verified empirically: running `finish-cycle` right after the
#     `--revise` below (before the manual commit) fails with
#     `E_REFUSED: working tree has untraced files: __threads__/<slug>/QUESTIONS.md`.
#
# Manual-commit decision (per lib.sh's header note: "decide --no-verify
# vs. PATH-shim at that call site and say which and why"): the agent's
# mid-cycle revise is committed here via a plain `git commit --no-verify`.
# The installed pre-commit hook `exec`s `umbod validate` by relying on
# `umbod` being resolvable on `PATH`, which this sandbox deliberately does
# NOT set up (every other invocation in this harness goes through
# `$UMBOD_BIN`'s absolute path, exactly to keep the scenario independent of
# the caller's PATH). `tests/precommit_e2e.rs` already owns the dedicated
# PATH-shim proof that the hook itself invokes `umbod validate` correctly;
# duplicating that plumbing here would add machinery unrelated to what
# this scenario exists to prove (the answer/dismiss/clear/revise mutation
# boundary), so `--no-verify` is the right call at this one call site.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
source "$SCRIPT_DIR/lib.sh"

resolve_umbod_bin "${1:-target/release/umbod}"
new_sandbox

TOPIC="beta"

# --- PI session: init + seed a question -----------------------------------

run_umbod init "$TOPIC"
assert_clean "after init"

run_umbod ask -t "$TOPIC" "should the migration ship with a rollback script?"
run_umbod ack "$TOPIC"
assert_clean "after PI ack (Q-001 seeded)"
assert_all_pi_files_consistent "$TOPIC"

# --- agent session: begin-cycle, revise Q-001 mid-cycle -------------------
# Standing in for the worker session, per 02_full_cycle.sh's own
# convention (see that file's header for why this checkout is realistic,
# not evasive: PI and agent are different sessions, and `begin-cycle` is
# never invoked from `main` in production).

git checkout "topic/$TOPIC"
assert_clean "after agent checks out topic/$TOPIC"

run_umbod begin-cycle "$TOPIC"
assert_clean "after begin-cycle"

# `-i` without `-t`: infers the topic from the `topic/<slug>` HEAD, per
# `umbod ask --help`'s documented inference (never guesses when HEAD is
# not on a topic branch, but here it is).
run_umbod ask -i Q-001 --revise "revised: does the migration need a rollback script AND a dry-run flag?"

# Expected shape: only QUESTIONS.md modified-not-committed — `ask` never
# commits, by design (same reasoning 01_pi_lifecycle.sh documents for the
# PI-side `ask`).
porcelain="$(git status --porcelain)"
expected=" M __threads__/$TOPIC/QUESTIONS.md"
if [[ "$porcelain" != "$expected" ]]; then
    echo "  [FAIL] after ask --revise: expected exactly [$expected], got:" >&2
    echo "$porcelain" | sed 's/^/    /' >&2
    record_fail "unexpected porcelain shape after agent-side ask --revise"
fi
pass "after ask --revise: QUESTIONS.md modified-not-committed, as designed"

# The agent commits its own mid-cycle edit — see the file header for why
# this is realistic (not a workaround) and why `--no-verify` is the right
# call at this one manual-commit site.
git add "__threads__/$TOPIC/QUESTIONS.md"
git commit --no-gpg-sign --no-verify -q -m "agent: revise Q-001 mid-cycle"
assert_clean "after agent commits the Q-001 revision"

# `finish-cycle` refuses an unauthored (still-template) WORKLOG — see
# 02_full_cycle.sh's header for the identical pattern.
WORKLOG="__threads__/$TOPIC/cycles/cycle-000/WORKLOG.md"
if [[ ! -e "$WORKLOG" ]]; then
    record_fail "expected WORKLOG at $WORKLOG after begin-cycle"
fi
chmod u+w "$WORKLOG"
printf '\n- revised Q-001 mid-cycle after re-reading the rollback requirements\n' >> "$WORKLOG"

run_umbod finish-cycle "$TOPIC" --outcome open --next-decision "PI to review the Q-001 revision"
assert_clean "after finish-cycle"

# `finish-cycle` realigns HEAD back to main for the PI.
current_branch="$(git rev-parse --abbrev-ref HEAD)"
if [[ "$current_branch" != "main" ]]; then
    record_fail "expected HEAD back on main after finish-cycle, got: $current_branch"
fi

# --- PI session again: answer, dismiss, clear -----------------------------

# Partial-topic pattern (`bet` substring-matches `beta`) resolving to
# exactly one topic, per `umbod answer --help`'s documented pattern
# resolution.
PARTIAL="${TOPIC:0:3}"

run_umbod answer -t "$PARTIAL" -i Q-001 "yes — ship with both a rollback script and a dry-run flag"

run_umbod questions -t "$TOPIC" -i Q-001 --status all --json
after_answer="$UMBOD_STDOUT"
if ! grep -q '"status": *"answered"' <<< "$after_answer"; then
    echo "    questions --json: $after_answer" >&2
    record_fail "expected status=answered after 'answer' fills the open question"
fi
pass "after answer: Q-001 open -> answered"

run_umbod answer -t "$TOPIC" -i Q-001 --dismiss

run_umbod questions -t "$TOPIC" --status dismissed --full
dismissed_full="$UMBOD_STDOUT"
if ! grep -q "dismissed by the PI" <<< "$dismissed_full"; then
    echo "    questions --full: $dismissed_full" >&2
    record_fail "expected the auto-filled dismissal reason in 'questions --status dismissed --full'"
fi
pass "after answer --dismiss: auto-filled reason visible in 'questions --full'"

run_umbod questions -t "$TOPIC" -i Q-001 --status all --json
after_dismiss="$UMBOD_STDOUT"
if ! grep -q '"status": *"dismissed"' <<< "$after_dismiss"; then
    echo "    questions --json: $after_dismiss" >&2
    record_fail "expected status=dismissed after 'answer --dismiss'"
fi
if ! grep -q '"dismissed_reason": *"[^"]' <<< "$after_dismiss"; then
    echo "    questions --json: $after_dismiss" >&2
    record_fail "expected a non-empty dismissed_reason in the JSON row"
fi
pass "after answer --dismiss: dismissed_reason populated in JSON"

run_umbod answer -t "$TOPIC" -i Q-001 --clear

run_umbod questions -t "$TOPIC" -i Q-001 --status all --json
after_clear="$UMBOD_STDOUT"
if ! grep -q '"status": *"answered"' <<< "$after_clear"; then
    echo "    questions --json: $after_clear" >&2
    record_fail "expected status=answered (NOT open) after 'answer --clear' on a dismissed-but-answered question"
fi
if grep -q '"status": *"open"' <<< "$after_clear"; then
    echo "    questions --json: $after_clear" >&2
    record_fail "'answer --clear' must revert to answered, not open, when a prior answer exists"
fi
pass "after answer --clear: Q-001 dismissed -> answered (not open)"

# --- PI session: commit the answer/dismiss/clear trail, verify clean -----

run_umbod ack "$TOPIC"
assert_clean "after final PI ack"
assert_all_pi_files_consistent "$TOPIC"

summary
