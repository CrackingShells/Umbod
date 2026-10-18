#!/usr/bin/env bash
# 1d: SIGKILL begin-cycle / finish-cycle at increasing delays; classify leftover state; try recovery
source "$(dirname "$0")/lib.sh"
which_cmd="${1:-begin}"
hdr "S1.2 kill sweep: $which_cmd-cycle"
# template: realistic project, in-progress or ready
if [ "$which_cmd" = begin ]; then
  realistic_project tplB || exit 1; git checkout -q topic/alpha
else
  realistic_project tplF inprogress || exit 1
  # make worklog authored & committed already (done in setup); HEAD on topic/alpha
fi
TPL="$SB"; cd "$FAULTS_DIR"
for d in ${DELAYS:-0.01 0.02 0.03 0.04 0.05 0.06 0.08 0.10 0.12 0.15 0.18 0.22 0.27 0.33 0.40}; do
  clone_sb "$TPL" "k$which_cmd"
  if [ "$which_cmd" = begin ]; then args=(begin-cycle alpha); else args=(finish-cycle alpha --outcome open --next-decision continue); fi
  "$UMBOD_BIN" --no-color "${args[@]}" >/dev/null 2>&1 &
  pid=$!; sleep "$d"; kill -9 $pid 2>/dev/null; wait $pid 2>/dev/null; rc=$?
  killed=$([ $rc -eq 137 ] && echo KILLED || echo "exited($rc)")
  cyc="$(ls __threads__/alpha/cycles 2>/dev/null | tr '\n' ' ')"
  lock=$([ -e .git/index.lock ] && echo LOCK || echo nolock)
  printf 'delay=%-5s %-10s %s cycles=[%s] %s git=[%s]\n' "$d" "$killed" "$(headinfo)" "$cyc" "$lock" "$(gstat)"
  u validate; printf '    validate=%s | ' "$U_EC"
  u status; echo "status=$U_EC: $(echo "$U_OUT" | tail -n +2 | tr -s ' ' | tr '\n' '/' | cut -c1-110)"
done
