#!/usr/bin/env bash
# 1e': timeline of finish-cycle kill points (which intermediate states exist at all?)
source "$(dirname "$0")/lib.sh"
hdr "S1.3b finish-cycle kill timeline"
realistic_project tplF inprogress || exit 1; TPL="$SB"; cd "$FAULTS_DIR"
for d in $(seq 0.020 0.004 0.140); do
  clone_sb "$TPL" tl
  "$UMBOD_BIN" --no-color finish-cycle alpha --outcome open --next-decision continue >/dev/null 2>&1 & pid=$!; sleep "$d"; kill -9 $pid 2>/dev/null; wait $pid 2>/dev/null; rc=$?
  printf '%s rc=%-3s HEAD=%-11s topicHead=%-40.40s mainHead=%-40.40s tag=%s hashref=%s files=%s ctr=%s\n' "$d" $rc "$(git symbolic-ref -q --short HEAD)" "$(git log -1 --format=%s topic/alpha)" "$(git log -1 --format=%s main)" "$(git tag -l cycle/alpha/002|wc -l|tr -d ' ')" "$(git for-each-ref refs/umbod/cycle-hashes/alpha/002|wc -l|tr -d ' ')" "$(ls __threads__/alpha/cycles/cycle-002 | tr '\n' ',')" "$(cat __threads__/alpha/.umbod/counter)"
  rm -rf "$SB"
done
