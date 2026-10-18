#!/usr/bin/env bash
# 1a: stale .git/index.lock present when worker runs begin-cycle (also finish-cycle)
source "$(dirname "$0")/lib.sh"
hdr "S1.1a begin-cycle with pre-existing .git/index.lock"
realistic_project s11 || exit 1
git checkout -q topic/alpha
touch .git/index.lock
echo "--- before: $(headinfo) fp=$(state_fp)"
probe begin-cycle begin-cycle alpha
echo "--- after: $(headinfo); cycles on disk: $(ls __threads__/alpha/cycles | tr '\n' ' '); snapshot refs: $(git for-each-ref refs/umbod/snapshots --format='%(refname:short)' | tr '\n' ' ')"
probe validate validate
probe status status
probe doctor doctor
git checkout -q main 2>&1 | head -2
probe repair-dry repair alpha
probe repair-confirm repair alpha --confirm
echo "--- recovery: remove lock, retry begin-cycle"
rm -f .git/index.lock
git checkout -q topic/alpha
probe begin-cycle-retry begin-cycle alpha
probe begin-cycle-retry-abortprior begin-cycle alpha --abort-prior
probe validate-after validate
echo "--- final: $(headinfo); cycles: $(ls __threads__/alpha/cycles | tr '\n' ' ')"
