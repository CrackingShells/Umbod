#!/usr/bin/env bash
# does begin-cycle gate on (a) state needs-pi-review, (b) open hard question when pi-reviewed?
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
tmpl_q; clone_sb "$T_Q" g
echo "state: $(grep ^state: $T/STATUS.md) ; open Qs: $(grep -c '^\*answer:\*$' $T/QUESTIONS.md)"
one begin-cycle-from-needs-pi-review begin-cycle alpha
echo "  state now: $(grep ^state: $T/STATUS.md) $(headinfo | cut -c1-40)"; worklog_write alpha w; git add -A; git commit --no-verify -q -m w; one finish-cycle finish-cycle alpha --outcome open --next-decision go
echo "  -- recovery from dead-end: abort-cycle"; one abort-cycle abort-cycle alpha; git status --short | head -3
cd "$FAULTS_DIR"; clone_sb "$T_Q" g
echo "=== after PI ack WITHOUT answering the hard question"
one ack ack alpha; echo "  state: $(grep ^state: $T/STATUS.md)"
one next next; one next-explain next --explain
one begin-cycle begin-cycle alpha; echo "  state now: $(grep ^state: $T/STATUS.md)  open hard Qs still: $(grep -c '^\*answer:\*$' $T/QUESTIONS.md)"
