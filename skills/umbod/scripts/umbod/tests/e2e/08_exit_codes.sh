#!/usr/bin/env bash
# tests/e2e/08_exit_codes.sh — real process $? at the CLI boundary.
#
# The v0.9.2 campaign (`__roadmap__/umbod-v0-9-2-exit-codes/`) retyped 36
# call sites that used to fall through to the hardcoded `E_INTERNAL`
# (exit 15) fallback in `main.rs::format_error`, mapping each to the
# exit code `docs/cli.md` already promised. Every OTHER leaf in that
# campaign proves its fix with an IN-PROCESS test: construct the domain
# error, downcast it, assert the `UmbodError` variant. Those tests are
# real, but they all share one blind spot — they never leave the
# process, so they can never observe whether `main()` actually turns
# that variant into the `$?` a shell script would see. This scenario is
# the one proof in the whole campaign that closes that gap: every
# assertion below runs the compiled binary as a subprocess and reads
# its real exit status, the same way an external caller's shell would.
#
# Two of the commands below are the exact regressions R01 recorded live
# (`__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md`,
# "Evidence" section): `umbod close nonexistent-topic` and
# `umbod priority nonexistent-topic high` both used to print
# `error[E_INTERNAL]` and exit 15 despite `docs/cli.md` documenting `4`
# (`E_NOTFOUND`) for exactly this case. They are asserted first, by
# themselves, as named regression cases — not folded anonymously into
# the general not-found category — so a future regression on either
# one names itself immediately instead of hiding behind the other.
#
# Deliberately NOT covered here: `umbod ask -t <ambiguous-pattern>`.
# That path's exit code (7 vs. 8) is owned by
# `call_sites/topic_match_ambiguous_unification.md`, which was still in
# adversarial review (not yet on this integration branch) when this
# scenario was authored. Asserting it here would pin a number this
# script does not control.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
source "$SCRIPT_DIR/lib.sh"

resolve_umbod_bin "${1:-target/release/umbod}"
new_sandbox

# ---------------------------------------------------------------------------
# assert_exit_code <expected> <args...>
#
# lib.sh only ships run_umbod (assert exit 0) and run_umbod_expect_fail
# (assert nonzero) — neither checks a SPECIFIC code, which is the whole
# point of this scenario. Built directly on lib.sh's own
# `_run_umbod_raw` (the same primitive run_umbod/run_umbod_expect_fail
# use) so the capture of `$?` happens on the very next line after the
# subprocess exits, with nothing — no echo, no pipe, no subshell —
# intervening. That ordering is the one thing this whole scenario
# exists to get right (see the module header and lib.sh's own
# record_fail comment).
# ---------------------------------------------------------------------------
assert_exit_code() {
    local expected="$1"
    shift
    _run_umbod_raw "$@"
    local actual="$UMBOD_EXIT"
    if [[ "$actual" -ne "$expected" ]]; then
        echo "    stdout: $UMBOD_STDOUT" >&2
        echo "    stderr: $UMBOD_STDERR" >&2
        record_fail "umbod $* — expected exit $expected, got $actual"
    fi
    pass "umbod $* — exit $actual (expected $expected)"
}

TOPIC="alpha"

run_umbod init "$TOPIC"
assert_clean "after init $TOPIC"

# ---------------------------------------------------------------------------
# R01 regression captures — must both be 4, were both 15 before this
# campaign.
# ---------------------------------------------------------------------------
assert_exit_code 4 close nonexistent-topic
assert_exit_code 4 priority nonexistent-topic high

# ---------------------------------------------------------------------------
# Category: unknown topic slug -> E_NOTFOUND (4)
# ---------------------------------------------------------------------------
assert_exit_code 4 pause nonexistent-topic
assert_exit_code 4 resume nonexistent-topic

# ---------------------------------------------------------------------------
# Category: policy refusal -> E_REFUSED (7)
#
# Close the real topic, then try to re-prioritise it: priority.rs
# explicitly refuses on a Closed topic ("re-prioritising a closed topic
# is meaningless").
# ---------------------------------------------------------------------------
run_umbod close "$TOPIC"
assert_clean "after close $TOPIC"
assert_exit_code 7 priority "$TOPIC" high

# ---------------------------------------------------------------------------
# Category: malformed slug -> E_ARGUMENT (8)
#
# `HEAD` fails SLUG_PATTERN (`^[a-z][a-z0-9_-]*$`) on its leading
# uppercase letter, caught by validate_slug before any filesystem
# write.
# ---------------------------------------------------------------------------
assert_exit_code 8 init HEAD
assert_clean "after rejected init HEAD (no partial write)"

# ---------------------------------------------------------------------------
# Category: corrupt STATUS.md -> E_SCHEMA (2)
#
# Scaffold a fresh topic normally, then corrupt its STATUS.md directly
# on disk (bypassing umbod entirely) with content that has no leading
# `---` fence at all, so parse_status hits
# StatusError::MissingFrontmatter -> UmbodError::SchemaInvalid.
# `umbod pause` is the read that surfaces it.
# ---------------------------------------------------------------------------
BETA="beta"
run_umbod init "$BETA"
assert_clean "after init $BETA"

STATUS_PATH="__threads__/$BETA/STATUS.md"
printf 'this is not yaml frontmatter at all\njust garbage text\n' > "$STATUS_PATH"

assert_exit_code 2 pause "$BETA"

# Exit 2 is AMBIGUOUS: E_SCHEMA and a clap usage error share it (clap exits via
# its own std::process::exit and never reaches format_error). `pause <topic>` is
# a valid command line, so the 2 above can only be E_SCHEMA today — but asserting
# the number alone would still pass if a future edit made the invocation
# malformed. Pin the stable code too, so this can never pass for the wrong reason.
if [[ "$UMBOD_STDERR" == *"E_SCHEMA"* ]]; then
    pass "corrupt STATUS.md — stderr carries E_SCHEMA (not a clap usage error)"
else
    record_fail "corrupt STATUS.md — exit 2 was not E_SCHEMA; stderr: $UMBOD_STDERR"
fi

summary
