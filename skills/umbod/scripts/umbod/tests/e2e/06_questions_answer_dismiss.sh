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
# v0.8.1 addendum (second "gamma" topic, PI-side only, appended below the
# original "beta" flow): `--show` x `--full` narrowing, the `--add`/
# `--replace` refusal-on-no-answer / success-with-answer pair, and the
# composed `--clear`/auto-filled-`--dismiss` summary line — see the comment
# block above the `TOPIC2="gamma"` section for why a second topic was
# needed instead of extending "beta" further.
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

# ---------------------------------------------------------------------------
# v0.8.1 regression coverage, process-boundary edition.
#
# Three behaviours land in this patch release, all previously unasserted at
# the process boundary (in-process tests exercise `apply_mutation`/the
# render functions directly and never cross a fresh-process `umbod
# questions`/`umbod answer` invocation, which is exactly where two of these
# three were found):
#   1. `--show` x `--full` narrowing (the user-reported defect this release
#      exists to fix): `--show question --full` must render the prompt and
#      hide the answer body and the dismissal reason; `--show answer --full`
#      is the mirror image; default/`--show pair --full` shows everything.
#   2. `answer --add`/`--replace` REFUSE (E_REFUSED, exit 7) on a question
#      with no existing answer, and SUCCEED on one that already has an
#      answer. Both directions are asserted — a guard broad enough to
#      refuse legitimate appends would still pass a refusal-only test.
#   3. The composed summary line: `answer --clear` on a dismissed-AND-
#      answered question must show BOTH the `dismissed → answered`
#      transition AND the detail naming the revealed answer, in one human
#      line; `answer --dismiss` with no explicit reason must show its
#      auto-filled reason IN FULL (106 chars, under the 120-char detail
#      cap), never truncated with "...".
#
# A second, fresh topic ("gamma") carries all three checks instead of
# layering more mutations onto "beta"'s Q-001 above, because each behaviour
# needs its own clean precondition that "beta"'s end state does not offer:
#   - Behaviour 1 needs one row with a REAL non-empty answer and a
#     DIFFERENT row with a REAL non-empty dismissal reason, both live in the
#     same filtered set at once. An all-open fixture (or one where the
#     answer/reason text is empty) would make "the answer text is absent
#     under --show question" trivially true because there is no answer text
#     to find in the first place — the negative (absence) assertions below
#     are only meaningful because the SAME text is proven present under the
#     other `--show` mode with `grep -q`.
#   - Behaviour 2's refusal direction needs a question with NO existing
#     answer at all; "beta"'s Q-001 already has one by this point.
#   - Behaviour 3's auto-filled-reason length check needs a question that
#     has NEVER been through begin-cycle/finish-cycle: `default_dismiss_reason`
#     (src/questions.rs) folds `latest_cycle()` into the reason text, and
#     that text is 106 chars only when `latest_cycle` is `None` (rendered as
#     `(none)`) — "beta" already ran a full cycle above, so re-using it here
#     would exercise the `cycle-000` (109-char) case instead of the
#     106-char case this item explicitly calls out.
#
# Everything below stays PI-side (`ask` + `answer`), invoked from `main`,
# with no further checkout/begin-cycle/finish-cycle choreography needed:
# `ask` has no branch gate (see this file's header) and `answer` requires
# HEAD on the working branch, which is exactly where `finish-cycle` left us
# above.

TOPIC2="gamma"
run_umbod init "$TOPIC2"
assert_clean "after init $TOPIC2"

# Q-001: answered half of the --show narrowing pair (behaviour 1); also the
# --add/--replace SUCCESS target (behaviour 2, "other direction").
run_umbod ask -t "$TOPIC2" "should the export job compress its output files?"
# Q-002: dismissed half of the --show narrowing pair (behaviour 1).
run_umbod ask -t "$TOPIC2" "should archived rows appear in the nightly export?"
# Q-003: the --add/--replace REFUSAL target (never answered) and the
# auto-filled dismiss-reason full-length target (never cycled).
run_umbod ask -t "$TOPIC2" "does the retry policy need exponential backoff?"
# Q-004: the answer -> dismiss -> clear composed-summary target (behaviour 3).
run_umbod ask -t "$TOPIC2" "should the batch job alert on partial failures?"
run_umbod ack "$TOPIC2"
assert_clean "after $TOPIC2 seed questions acked"

# --- Behaviour 1 setup: one real answer, one real dismissal reason --------

run_umbod answer -t "$TOPIC2" -i Q-001 "yes -- use gzip level 6 for every export batch"
run_umbod answer -t "$TOPIC2" -i Q-002 --dismiss "archived-row handling was moved to a separate reconciliation job last sprint"

# --- Behaviour 1: --show question --full hides the answer AND the reason --

run_umbod questions -t "$TOPIC2" --status all --show question --full
show_question_full="$UMBOD_STDOUT"
if ! grep -q "compress its output files" <<< "$show_question_full"; then
    echo "    questions --full: $show_question_full" >&2
    record_fail "--show question --full: expected Q-001's prompt to render"
fi
if ! grep -q "appear in the nightly export" <<< "$show_question_full"; then
    echo "    questions --full: $show_question_full" >&2
    record_fail "--show question --full: expected Q-002's prompt to render"
fi
# Negative assertions — the defining check for behaviour 1. "gzip level 6"
# and "reconciliation job last sprint" are each proven present under the
# OTHER --show mode below, so their absence here is not vacuous.
if grep -q "gzip level 6" <<< "$show_question_full"; then
    echo "    questions --full: $show_question_full" >&2
    record_fail "--show question --full: answer body leaked (must be hidden)"
fi
if grep -q "reconciliation job last sprint" <<< "$show_question_full"; then
    echo "    questions --full: $show_question_full" >&2
    record_fail "--show question --full: dismissal reason leaked (must be hidden)"
fi
pass "--show question --full: prompts shown, answer body AND dismissal reason both hidden"

# --- Behaviour 1: --show answer --full hides the prompts, shows the rest --

run_umbod questions -t "$TOPIC2" --status all --show answer --full
show_answer_full="$UMBOD_STDOUT"
if ! grep -q "gzip level 6" <<< "$show_answer_full"; then
    echo "    questions --full: $show_answer_full" >&2
    record_fail "--show answer --full: expected Q-001's answer body to render"
fi
if ! grep -q "reconciliation job last sprint" <<< "$show_answer_full"; then
    echo "    questions --full: $show_answer_full" >&2
    record_fail "--show answer --full: expected Q-002's dismissal reason to render"
fi
if grep -q "compress its output files" <<< "$show_answer_full"; then
    echo "    questions --full: $show_answer_full" >&2
    record_fail "--show answer --full: Q-001's prompt leaked (must be hidden)"
fi
if grep -q "appear in the nightly export" <<< "$show_answer_full"; then
    echo "    questions --full: $show_answer_full" >&2
    record_fail "--show answer --full: Q-002's prompt leaked (must be hidden)"
fi
pass "--show answer --full: answer body AND dismissal reason shown, prompts both hidden"

# --- Behaviour 1: default/--show pair --full renders everything -----------

run_umbod questions -t "$TOPIC2" --status all --full
pair_full_default="$UMBOD_STDOUT"
run_umbod questions -t "$TOPIC2" --status all --show pair --full
pair_full_explicit="$UMBOD_STDOUT"
for label_and_output in "default:$pair_full_default" "explicit --show pair:$pair_full_explicit"; do
    label="${label_and_output%%:*}"
    output="${label_and_output#*:}"
    for needle in "compress its output files" "appear in the nightly export" "gzip level 6" "reconciliation job last sprint"; do
        if ! grep -q "$needle" <<< "$output"; then
            echo "    questions --full ($label): $output" >&2
            record_fail "--full ($label): expected [$needle] to render with both halves shown"
        fi
    done
done
pass "--full (default and explicit --show pair): prompts, answer body, and dismissal reason all shown"

# --- Behaviour 2: --add/--replace REFUSE with no existing answer ----------

run_umbod_expect_fail answer -t "$TOPIC2" -i Q-003 --add "adding text to a question with no answer yet"
if [[ "$UMBOD_EXIT" -ne 7 ]]; then
    record_fail "answer --add with no existing answer: expected exit 7, got $UMBOD_EXIT"
fi
if ! grep -q "E_REFUSED" <<< "$UMBOD_STDERR"; then
    echo "    stderr: $UMBOD_STDERR" >&2
    record_fail "answer --add with no existing answer: expected E_REFUSED on stderr"
fi
pass "answer --add on a question with no existing answer: E_REFUSED, exit 7"

run_umbod_expect_fail answer -t "$TOPIC2" -i Q-003 --replace "replacing text on a question with no answer yet"
if [[ "$UMBOD_EXIT" -ne 7 ]]; then
    record_fail "answer --replace with no existing answer: expected exit 7, got $UMBOD_EXIT"
fi
if ! grep -q "E_REFUSED" <<< "$UMBOD_STDERR"; then
    echo "    stderr: $UMBOD_STDERR" >&2
    record_fail "answer --replace with no existing answer: expected E_REFUSED on stderr"
fi
pass "answer --replace on a question with no existing answer: E_REFUSED, exit 7"

# Prove the two refusals above were true no-ops: Q-003 must still be open
# with no answer, not silently mutated on the way to the refusal.
run_umbod questions -t "$TOPIC2" -i Q-003 --status all --json
q3_after_refusals="$UMBOD_STDOUT"
if ! grep -q '"status": *"open"' <<< "$q3_after_refusals"; then
    echo "    questions --json: $q3_after_refusals" >&2
    record_fail "Q-003 must remain open after refused --add/--replace"
fi
if ! grep -q '"answer": *null' <<< "$q3_after_refusals"; then
    echo "    questions --json: $q3_after_refusals" >&2
    record_fail "Q-003 must still have no answer after refused --add/--replace"
fi
pass "Q-003 untouched (open, no answer) after both refusals"

# --- Behaviour 2, other direction: --add/--replace SUCCEED once an answer
# already exists. This is the non-vacuousness check the item calls out by
# name: an over-broad guard that rejects legitimate appends would still
# pass the refusal checks above, so both directions must be proven.

run_umbod answer -t "$TOPIC2" -i Q-001 --add "additionally ship a manifest checksum for the archive tarball"
run_umbod questions -t "$TOPIC2" -i Q-001 --status all --json
q1_after_add="$UMBOD_STDOUT"
if ! grep -q "gzip level 6" <<< "$q1_after_add"; then
    echo "    questions --json: $q1_after_add" >&2
    record_fail "--add must PRESERVE the pre-existing answer text"
fi
if ! grep -q "manifest checksum" <<< "$q1_after_add"; then
    echo "    questions --json: $q1_after_add" >&2
    record_fail "--add must APPEND the new text"
fi
pass "answer --add on a question with an existing answer: succeeds, preserves + appends"

run_umbod answer -t "$TOPIC2" -i Q-001 --replace "final answer: use zstd level 9 instead of gzip"
run_umbod questions -t "$TOPIC2" -i Q-001 --status all --json
q1_after_replace="$UMBOD_STDOUT"
if grep -q "gzip level 6" <<< "$q1_after_replace"; then
    echo "    questions --json: $q1_after_replace" >&2
    record_fail "--replace must NOT preserve the old answer text"
fi
if ! grep -q "zstd level 9" <<< "$q1_after_replace"; then
    echo "    questions --json: $q1_after_replace" >&2
    record_fail "--replace must contain the new answer text"
fi
pass "answer --replace on a question with an existing answer: succeeds, overwrites"

# --- Behaviour 3: auto-filled dismiss reason renders IN FULL (106 chars) --
# Q-003 is still open, unanswered, and has never been through a cycle, so
# `latest_cycle` is `None` and `default_dismiss_reason` renders the
# `(none)` branch: `dismissed by PI: Question was dismissed by the PI on
# <date>. Last cycle prior to dismissal was: (none)` = 106 chars, safely
# under the 120-char detail cap. A different fixture (e.g. re-using "beta",
# which already ran a full cycle) would hit the `cycle-000` branch (109
# chars) instead — still under the cap, but not the specific 106-char case
# this item names.

run_umbod answer -t "$TOPIC2" -i Q-003 --dismiss
dismiss_auto_summary="$UMBOD_STDOUT"
if [[ "$dismiss_auto_summary" == *"..."* ]]; then
    echo "    answer --dismiss summary: $dismiss_auto_summary" >&2
    record_fail "auto-filled dismiss reason must render in full, not truncated with '...'"
fi
if ! grep -q "Last cycle prior to dismissal was: (none)" <<< "$dismiss_auto_summary"; then
    echo "    answer --dismiss summary: $dismiss_auto_summary" >&2
    record_fail "expected the auto-filled reason's tail (proof the 106-char string survived the 120-char cap whole)"
fi
pass "answer --dismiss with no explicit reason: 106-char auto-fill renders in full, no truncation"

# --- Behaviour 3: --clear's composed summary carries BOTH halves ----------
# One human line must show the `dismissed -> answered` transition AND the
# detail naming the revealed answer — not one or the other.

run_umbod answer -t "$TOPIC2" -i Q-004 "yes, page on-call above a 5 percent failure rate"
run_umbod answer -t "$TOPIC2" -i Q-004 --dismiss "superseded by the on-call paging policy already answered above"
run_umbod answer -t "$TOPIC2" -i Q-004 --clear
clear_summary="$UMBOD_STDOUT"
if ! grep -q "dismissed → answered" <<< "$clear_summary"; then
    echo "    answer --clear summary: $clear_summary" >&2
    record_fail "expected the 'dismissed -> answered' transition half of the composed summary"
fi
if ! grep -q "revealed existing answer" <<< "$clear_summary"; then
    echo "    answer --clear summary: $clear_summary" >&2
    record_fail "expected the 'revealed existing answer' detail half of the composed summary"
fi
if ! grep -q "5 percent failure rate" <<< "$clear_summary"; then
    echo "    answer --clear summary: $clear_summary" >&2
    record_fail "expected the ACTUAL revealed answer text to appear alongside the transition"
fi
pass "answer --clear: one line composes the dismissed -> answered transition with the revealed-answer detail"

# --- Commit the gamma trail, verify clean ---------------------------------

run_umbod ack "$TOPIC2"
assert_clean "after final $TOPIC2 ack"
assert_all_pi_files_consistent "$TOPIC2"

summary
