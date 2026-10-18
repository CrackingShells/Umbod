#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
tmpl_idle; clone_sb "$T_IDLE" d; sed -i '' '1,/^---$/!b' $T/STATUS.md; printf 'broken\n' > $T/STATUS.md; git commit --no-verify -qam "break STATUS"
one begin-cycle begin-cycle alpha
echo "  after failed begin: $(headinfo | cut -c1-60) git=[$(gstat)] snaps=[$(git for-each-ref refs/umbod/snapshots --format='%(refname:short)' | sed 's#umbod/snapshots/alpha/##' | tr '\n' ' ')] topic STATUS broken on topic branch? $(git show topic/alpha:$T/STATUS.md | head -1)"
echo "  -- PI fixes STATUS on main, worker retries"
git checkout -q main 2>&1 | head -2; git checkout -q HEAD~1 -- $T/STATUS.md; git commit --no-verify -q -m "fix STATUS"
one begin-cycle-retry begin-cycle alpha
one begin-cycle-abort-prior begin-cycle alpha --abort-prior
echo "  END: $(headinfo | cut -c1-60) git=[$(gstat)] validate=$( u validate; echo $U_EC) state=$(grep ^state: $T/STATUS.md)"
