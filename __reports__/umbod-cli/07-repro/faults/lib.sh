#!/usr/bin/env bash
# lib.sh - shared helpers for umbod fault-injection scenarios.
set -uo pipefail
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null NO_COLOR=1
FAULTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
UMBOD_BIN=${UMBOD_BIN:?set UMBOD_BIN to the umbod binary under test}
export UMBOD_BIN
SBROOT="${UMBOD_REPRO_WORK:-${TMPDIR:-/tmp}/umbod-repro}/faults"
mkdir -p "$SBROOT"
# PATH shim so the umbod-installed pre-commit hook (exec umbod validate) resolves
SHIM="$SBROOT/bin"; mkdir -p "$SHIM"; ln -sf "$UMBOD_BIN" "$SHIM/umbod"; export PATH="$SHIM:$PATH"

# u <args>: run umbod in current sandbox (cwd), print nothing; sets U_OUT U_EC
u() { U_OUT="$("$UMBOD_BIN" --no-color "$@" 2>&1)"; U_EC=$?; }

# new_project <name> : fresh sandbox, cd into it, topic alpha scaffolded.
new_project() {
  SB="$SBROOT/$1.$$"
  rm -rf "$SB"; mkdir -p "$SB"; cd "$SB"
  export HOME="$SB/.home"; mkdir -p "$HOME"
  export UMBOD_CONFIG_DIR="$SB/.config/umbod"
  git init -q -b main
  git config user.name tester; git config user.email t@invalid.local
  git config umbod.agent.name "test-agent"; git config umbod.agent.email "agent@invalid.local"
  echo "# seed" > README.md; git add README.md; git commit --no-gpg-sign -q -m seed
}

# worklog_write <topic> <text> : append to the open cycle's worklog
worklog_write() {
  local t="$1" w; w="$(ls -d __threads__/$t/cycles/cycle-* | sort | tail -1)/WORKLOG.md"
  chmod u+w "$w"; printf '\n- %s\n' "$2" >> "$w"
}

# full_cycle <topic> : begin on topic branch, write worklog, finish, PI ack. Fails loudly.
full_cycle() {
  local t="$1"
  git checkout -q "topic/$t" || { echo "SETUP FAIL checkout"; return 1; }
  u begin-cycle "$t"; [ $U_EC -eq 0 ] || { echo "SETUP FAIL begin: $U_OUT"; return 1; }
  worklog_write "$t" "did some work $(date +%s%N)"
  u finish-cycle "$t" --outcome open --next-decision "continue"; [ $U_EC -eq 0 ] || { echo "SETUP FAIL finish: $U_OUT"; return 1; }
  u ack "$t"; [ $U_EC -eq 0 ] || { echo "SETUP FAIL ack: $U_OUT"; return 1; }
}

# realistic_project <name> [inprogress] : topic alpha with 2 completed cycles (000,001);
# with "inprogress", begin-cycle 002 and write worklog (uncommitted), HEAD on topic/alpha.
realistic_project() {
  new_project "$1"
  u init alpha; [ $U_EC -eq 0 ] || { echo "SETUP FAIL init: $U_OUT"; return 1; }
  u inbox --append "please look at migration" alpha
  u ack alpha; [ $U_EC -eq 0 ] || { echo "SETUP FAIL ack0: $U_OUT"; return 1; }
  full_cycle alpha || return 1
  full_cycle alpha || return 1
  if [ "${2:-}" = inprogress ]; then
    git checkout -q topic/alpha
    u begin-cycle alpha; [ $U_EC -eq 0 ] || { echo "SETUP FAIL begin2: $U_OUT"; return 1; }
    worklog_write alpha "partial work in progress"
    git add -A; git -c core.hooksPath=/dev/null commit --no-gpg-sign -q -m "wip: intra-cycle work" 2>/dev/null || true
    # HEAD intentionally left on topic/alpha (the real mid-cycle state)
  fi
  return 0
}

# state_fp : fingerprint of all files (excl .git) + refs
state_fp() {
  { (find . -path ./.git -prune -o -path ./.home -prune -o -path ./.config -prune -o -type f -print | LC_ALL=C sort | xargs shasum 2>/dev/null)
    echo "--refs"; git for-each-ref --format='%(refname) %(objectname:short)' 2>/dev/null
    echo "--HEAD"; git symbolic-ref -q HEAD || git rev-parse HEAD; } | shasum | cut -c1-12
}
files_fp() { (find . -path ./.git -prune -o -path ./.home -prune -o -path ./.config -prune -o -type f -print | LC_ALL=C sort | xargs shasum 2>/dev/null) | shasum | cut -c1-12; }
gstat() { local s; s="$(git status --porcelain 2>&1 | head -8 | tr '\n' '|')"; echo "${s:-clean}"; }
headinfo() { echo "HEAD=$(git symbolic-ref -q --short HEAD || echo detached:$(git rev-parse --short HEAD)) tags=[$(git tag | tr '\n' ' ')] branches=[$(git branch --format='%(refname:short)' | tr '\n' ' ')]"; }

# probe <label> <cmd...> : run umbod with args, record exit, condensed output, file change, git status
probe() {
  local label="$1"; shift
  local before after
  before="$(state_fp)"
  u "$@"
  after="$(state_fp)"
  echo "### [$label] umbod $* -> exit $U_EC  (state $( [ "$before" = "$after" ] && echo UNCHANGED || echo CHANGED ); git: $(gstat))"
  local clean; clean="$(echo "$U_OUT" | sed "s#$SB#<SB>#g" | cut -c1-230)"
  echo "$clean" | head -${PROBE_LINES:-9} | sed 's/^/    | /'
  [ "$(echo "$clean" | wc -l)" -gt "${PROBE_LINES:-9}" ] && echo "    | ... ($(echo "$clean" | wc -l) lines total)"
  return 0
}

# standard_probes <topic> : detection + repair + natural next
detect_and_repair() {
  local t="${1:-alpha}"
  echo "--- state: $(headinfo)"
  probe validate validate
  probe doctor doctor
  probe status status
  probe next next
  probe repair-dry repair "$t"
  probe validate-fix-dry validate --fix
  probe repair-confirm repair "$t" --confirm
  echo "--- after repair: $(headinfo); validate again:"
  probe validate2 validate
}

# copy_template <src-sandbox> <dest-name> : clone a prepared sandbox dir, cd into it
clone_sb() {
  local dst="$SBROOT/$2.$$.$RANDOM"; rm -rf "$dst"; cp -R "$1" "$dst"; cd "$dst"
  export HOME="$dst/.home"; export UMBOD_CONFIG_DIR="$dst/.config/umbod"; SB="$dst"
}

# repair_from_main : repeat repair from PI branch if HEAD is elsewhere
repair_pi() {
  local cur; cur="$(git symbolic-ref -q --short HEAD || echo DETACHED)"
  if [ "$cur" != main ]; then
    echo "--- (HEAD=$cur; trying repair from here, then from main)"
  fi
}

hdr() { echo; echo "=================== $*"; }

# finish_flow : worker continues a cycle: ensure on topic/alpha, author worklog, commit, finish-cycle. Prints one line.
finish_flow() {
  local t="${1:-alpha}" out=""
  git checkout -q topic/$t 2>/dev/null || out="checkout-failed "
  worklog_write $t "post-recovery work" 2>/dev/null || out="${out}no-worklog "
  git add -A 2>/dev/null; git -c core.hooksPath=/dev/null commit --no-gpg-sign -q -m "wip: post-recovery" >/dev/null 2>&1
  u finish-cycle $t --outcome open --next-decision continue
  local fec=$U_EC; local fmsg; fmsg="$(echo "$U_OUT" | head -1 | sed "s#$SB#<SB>#g" | cut -c1-140)"
  echo "finish-cycle=$fec ($fmsg)"
}
# end_summary : compact end state
end_summary() {
  u validate; local v=$U_EC
  echo "END: $(headinfo | cut -c1-120) | status-state=$(grep -h '^state:' __threads__/alpha/STATUS.md 2>/dev/null) | validate=$v | git=[$(gstat)] | snaps=[$(git for-each-ref refs/umbod/snapshots --format='%(refname:short)' | sed 's#umbod/snapshots/alpha/##' | tr '\n' ' ')] | cycles=[$(ls __threads__/alpha/cycles 2>/dev/null | tr '\n' ' ')]"
}

# ---------------- scenario framework (one-line probes) ----------------
# one <label> <umbod args...>: run, print single line: exit, state-changed flag, git status, first lines
one() {
  local label="$1"; shift
  local b a; b="$(state_fp)"; u "$@"; a="$(state_fp)"
  local clean codes msg
  clean="$(echo "$U_OUT" | sed "s#$SB#<SB>#g" | grep -v '^$' | sed 's/^[▏ ]*//' | grep -v '^umbod [a-z-]* *[a-z0-9-]*$')"
  codes="$(echo "$clean" | grep -E '^code:' | sed 's/code: //' | sort | uniq -c | awk '{printf "%s x%s; ",$2,$1}')"
  if [ -n "$codes" ]; then msg="VIOLATIONS: $codes"; else msg="$(echo "$clean" | head -${ONE_LINES:-2} | tr '\n' '~')"; fi
  printf '  %-20s exit=%-2s %s git=[%s]\n      | %s\n' "$label" "$U_EC" "$([ "$b" = "$a" ] && echo "(ro)" || echo "(MUTATED)")" "$(gstat | cut -c1-110)" "$(echo "$msg" | cut -c1-${ONE_W:-300})"
}
tmpl_idle() { [ -n "${T_IDLE:-}" ] && return; realistic_project tplIdle || exit 1; T_IDLE="$SB"; cd "$FAULTS_DIR"; }
tmpl_q() { [ -n "${T_Q:-}" ] && return; realistic_project tplQ || exit 1
  git checkout -q topic/alpha; u begin-cycle alpha; u ask -t alpha --hard "Should we use method A or B?"; u ask -t alpha "Soft question?"
  worklog_write alpha "asked two questions"; git add -A; git commit --no-gpg-sign --no-verify -q -m "wip: questions"
  u finish-cycle alpha --outcome blocked-on-questions --next-decision "await PI"; [ $U_EC -eq 0 ] || { echo "SETUP FAIL finish q: $U_OUT"; exit 1; }
  T_Q="$SB"; cd "$FAULTS_DIR"; }
tpl_dir() { if [ "$1" = idle ]; then echo "${T_IDLE:-}"; elif [ "$1" = q ]; then echo "${T_Q:-}"; else echo "${T_MID:-}"; fi; }
tmpl_mid()  { [ -n "${T_MID:-}" ] && return; realistic_project tplMid inprogress || exit 1; T_MID="$SB"; cd "$FAULTS_DIR"; }

# commit_fault: attempt `git commit -am` WITH the umbod hook active; report; fall back to --no-verify
commit_fault() {
  git add -A >/dev/null 2>&1
  if out="$(git commit --no-gpg-sign -q -m "hand edit (fault)" 2>&1)"; then echo "  hook/git commit: PASSED (hook did not block)"; else
    echo "  hook/git commit: BLOCKED by pre-commit hook: $(echo "$out" | sed "s#$SB#<SB>#g" | grep -E 'code:|message:|error' | head -2 | tr '\n' ' ' | cut -c1-220)"
    git commit --no-gpg-sign --no-verify -q -m "hand edit (fault, --no-verify)" >/dev/null 2>&1 || echo "  (no-verify commit also failed: $(gstat))"
  fi
}

# worker_flow: checkout topic, begin, author worklog, commit, finish, back to main, PI ack
worker_flow() {
  git checkout -q topic/alpha 2>/dev/null || echo "  (note: manual 'git checkout topic/alpha' failed: $(git checkout topic/alpha 2>&1 | head -2 | tr '\n' ' ' | cut -c1-140); letting umbod begin-cycle do its own checkout from $(git symbolic-ref -q --short HEAD))"
  one begin-cycle begin-cycle alpha
  if [ $U_EC -eq 0 ] || [ "${FORCE_FINISH:-0}" = 1 ]; then
    worklog_write alpha "work after fault" 2>/dev/null; git add -A >/dev/null 2>&1; git commit --no-gpg-sign --no-verify -q -m "wip" >/dev/null 2>&1
    one finish-cycle finish-cycle alpha --outcome open --next-decision continue
    git checkout -q main 2>/dev/null
    one ack ack alpha
  fi
}

# std_report <name> <desc> <template:idle|mid> <fault-fn> [recovery-fn]
std_report() {
  local name="$1" desc="$2" tpl="$3" fault="$4" recover="${5:-}"
  hdr "$name :: $desc"
  case "$tpl" in idle) tmpl_idle; clone_sb "$T_IDLE" sc;; q) tmpl_q; clone_sb "$T_Q" sc;; *) tmpl_mid; clone_sb "$T_MID" sc;; esac
  $fault
  [ "${NO_COMMIT:-0}" = 1 ] || commit_fault
  echo "  fault state: $(headinfo | cut -c1-110) git=[$(gstat | cut -c1-100)]"
  one validate validate
  one doctor doctor
  one status status
  one next next
  one show show alpha
  local cur; cur="$(git symbolic-ref -q --short HEAD || echo DETACHED)"
  if [ "$cur" != main ]; then echo "  (HEAD=$cur; repair requires main)"; one repair-from-HEAD repair alpha; git checkout -q main 2>&1 | head -1; fi
  one repair-dry repair alpha
  local fb; fb="$(files_fp)"
  one repair-confirm repair alpha --confirm
  echo "      repair changed files? $([ "$fb" = "$(files_fp)" ] && echo no || echo YES); diffstat: $(git diff --stat HEAD 2>/dev/null | tail -3 | tr '\n' ';' | cut -c1-160)"
  one validate-fix-dry validate --fix
  one validate-after validate
  if [ "${SKIP_WORKER:-0}" != 1 ]; then echo "  -- worker/PI natural flow after fault (post-repair state):"; worker_flow; fi
  echo "  END: $(headinfo | cut -c1-100) validate_exit=$( u validate; echo $U_EC) git=[$(gstat | cut -c1-120)]"
  if [ -n "$recover" ]; then
    echo "  -- manual recovery: $recover"
    clone_sb "$(tpl_dir "$tpl")" rc; $fault; [ "${NO_COMMIT:-0}" = 1 ] || commit_fault >/dev/null
    $recover; echo "  after recovery: validate=$( u validate; echo $U_EC) git=[$(gstat | cut -c1-100)]"; SKIP_PRINT=1
    ONE_LINES=1 worker_flow; echo "  END(recovered): validate_exit=$( u validate; echo $U_EC) git=[$(gstat | cut -c1-100)]"
  fi
  cd "$FAULTS_DIR"
}
