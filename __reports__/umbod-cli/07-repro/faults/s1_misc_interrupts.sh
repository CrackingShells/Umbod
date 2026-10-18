#!/usr/bin/env bash
# S1.x deterministic mid-step failures (permissions / locks / hooks) for begin-cycle, finish-cycle, abort-cycle
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
detect() { # PI/worker detection probes from current state
  echo "  state: $(headinfo | cut -c1-100) git=[$(gstat | cut -c1-120)] cycles=[$(ls $T/cycles | tr '\n' ' ')] snaps=[$(git for-each-ref refs/umbod/snapshots --format='%(refname:short)' | sed 's#umbod/snapshots/alpha/##' | tr '\n' ' ')]"
  ONE_LINES=2 one validate validate; one status status; one next next
  local cur; cur="$(git symbolic-ref -q --short HEAD || echo DETACHED)"
  [ "$cur" != main ] && { one repair-from-HEAD repair alpha; git checkout -q main 2>&1 | head -1; }
  one repair-dry repair alpha; one repair-confirm repair alpha --confirm
}
SEL="${1:-all}"; want() { [ "$SEL" = all ] || [ "$SEL" = "$1" ]; }

if want 1.1b; then hdr "S1.1b finish-cycle with pre-existing .git/index.lock"
  tmpl_mid; clone_sb "$T_MID" s; touch .git/index.lock
  one finish-cycle finish-cycle alpha --outcome open --next-decision go
  detect
  echo "  -- recovery: rm .git/index.lock; finish-cycle again (HEAD=$(git symbolic-ref -q --short HEAD))"; rm -f .git/index.lock; git checkout -q topic/alpha 2>&1|head -1
  one finish-retry finish-cycle alpha --outcome open --next-decision go; echo "  END: validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-90) git=[$(gstat)]"; cd "$FAULTS_DIR"; fi

if want 1.1c; then hdr "S1.1c begin-cycle with read-only cycles/ dir (mkdir fails)"
  tmpl_idle; clone_sb "$T_IDLE" s; git checkout -q topic/alpha; chmod 555 $T/cycles
  one begin-cycle begin-cycle alpha
  detect
  echo "  -- recovery: chmod u+w; begin-cycle"; chmod 755 $T/cycles; git checkout -q topic/alpha 2>&1|head -1
  one begin-retry begin-cycle alpha; echo "  END: validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-90) git=[$(gstat)]"; cd "$FAULTS_DIR"; fi

if want 1.1d; then hdr "S1.1d finish-cycle: tag dir refs/tags/cycle/alpha read-only (tag creation fails after close commit)"
  tmpl_mid; clone_sb "$T_MID" s; chmod 555 .git/refs/tags/cycle/alpha
  one finish-cycle finish-cycle alpha --outcome open --next-decision go
  detect
  echo "  -- recovery: chmod u+w; finish-cycle again"; chmod 755 .git/refs/tags/cycle/alpha; git checkout -q topic/alpha 2>&1|head -1
  one finish-retry finish-cycle alpha --outcome open --next-decision go; echo "  END: validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-110) git=[$(gstat)]"; cd "$FAULTS_DIR"; fi

if want 1.1e; then hdr "S1.1e finish-cycle: .git/refs/heads read-only (main ref update fails at merge-back; close commit+tag already on topic)"
  tmpl_mid; clone_sb "$T_MID" s; chmod 555 .git/refs/heads
  one finish-cycle finish-cycle alpha --outcome open --next-decision go
  detect
  echo "  -- recovery: chmod u+w; finish-cycle again"; chmod 755 .git/refs/heads; git checkout -q topic/alpha 2>&1|head -1
  one finish-retry finish-cycle alpha --outcome open --next-decision go; echo "  END: validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-110) git=[$(gstat)]"; cd "$FAULTS_DIR"; fi

if want 1.1f; then hdr "S1.1f failing pre-commit hook (exit 1) during begin/finish (umbod uses libgit2 so should not fire)"
  tmpl_idle; clone_sb "$T_IDLE" s; printf '#!/bin/sh\necho HOOK-FAIL >&2\nexit 1\n' > .git/hooks/pre-commit; chmod +x .git/hooks/pre-commit
  git checkout -q topic/alpha; one begin-cycle begin-cycle alpha; worklog_write alpha x; git add -A; git commit --no-verify -q -m wip; one finish-cycle finish-cycle alpha --outcome open --next-decision go
  git checkout -q main 2>&1 | head -1; one ack ack alpha; echo "  END: validate=$( u validate; echo $U_EC) git=[$(gstat)]"; cd "$FAULTS_DIR"; fi

if want 1.4; then hdr "S1.4 abort-cycle on a normal open cycle (begin-cycle committed the WORKLOG template + worker committed work)"
  tmpl_mid; clone_sb "$T_MID" s
  echo "  state before: $(headinfo | cut -c1-90) git=[$(gstat)]"; git log --oneline -n 3 | sed 's/^/    /'
  one abort-cycle abort-cycle alpha
  echo "  tracked files dirty? $(gstat)"; git log --oneline -n 2 | sed 's/^/    /'
  ONE_LINES=2 one validate validate; one status status
  one begin-cycle begin-cycle alpha
  git status --short | head -5; ls $T/cycles/cycle-002 2>/dev/null
  worklog_write alpha "post-abort re-begin"; git add -A; git commit --no-verify -q -m wip2
  one finish-cycle finish-cycle alpha --outcome open --next-decision go; echo "  END: validate=$( u validate; echo $U_EC) git=[$(gstat)] $(headinfo | cut -c1-80)"
  echo "  does cycle-002 history keep the PRE-abort worklog? $(git log --oneline --all -- $T/cycles/cycle-002/WORKLOG.md | wc -l) commits touch it"; cd "$FAULTS_DIR"; fi

if want 1.5; then hdr "S1.5 abort-cycle right after begin-cycle (no worker commit)"
  tmpl_idle; clone_sb "$T_IDLE" s; git checkout -q topic/alpha; u begin-cycle alpha
  echo "  after begin: git=[$(gstat)] $(git log --oneline -n 2 | tr '\n' ';')"
  one abort-cycle abort-cycle alpha; echo "  git log: $(git log --oneline -n 3 | tr '\n' ';')"; one begin-cycle begin-cycle alpha; cd "$FAULTS_DIR"; fi
