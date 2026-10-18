#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
tmpl_idle; clone_sb "$T_IDLE" d; git rm -rq -f $T/cycles/cycle-001; git commit --no-verify -q -m "rm cycle-001"
u begin-cycle alpha; echo "begin: $U_EC"; worklog_write alpha "NEW narrative for the reused cycle number"; git add -A; git commit --no-verify -q -m wip
u finish-cycle alpha --outcome open --next-decision go; echo "finish: $U_EC: $(echo "$U_OUT" | head -3 | tr '\n' ' ')"
echo "tag001 -> $(git log -1 --format='%h %s' cycle/alpha/001) ; tag002 exists? $(git tag -l cycle/alpha/002)"
echo "main log:"; git log --oneline --first-parent -n 6 main | sed 's/^/  /'
echo "all commits mentioning close cycle-001: $(git log --all --format='%h %s' --grep='close cycle-001' | tr '\n' ';')"
echo "cycle-001 files on main: $(ls -l $T/cycles/cycle-001 | tail -n +2 | awk '{print $1,$NF}' | tr '\n' ';')"
echo "HANDOFF present? $(ls $T/cycles/cycle-001/HANDOFF.md 2>&1 | tail -1)  STATUS state: $(grep ^state: $T/STATUS.md)"
u validate; echo "validate: $U_EC $(echo "$U_OUT" | grep -E 'code:|message:' | head -2 | tr '\n' ' ')"
u status; echo "$U_OUT"
