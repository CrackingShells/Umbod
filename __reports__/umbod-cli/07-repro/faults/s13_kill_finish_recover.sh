#!/usr/bin/env bash
# 1e: kill finish-cycle at fine delays; group by leftover signature; detection + recoveries; compare to clean result
source "$(dirname "$0")/lib.sh"
hdr "S1.3 finish-cycle SIGKILL fine sweep + recovery"
realistic_project tplF inprogress || exit 1; TPL="$SB"
clone_sb "$TPL" ref; t0=$(python3 -c 'import time;print(time.time())'); u finish-cycle alpha --outcome open --next-decision continue; t1=$(python3 -c 'import time;print(time.time())')
echo "REFERENCE clean finish: ec=$U_EC duration=$(python3 -c "print(round($t1-$t0,3))")s"; end_summary
REF_TREE="$(git rev-parse HEAD^{tree})"; REF_LOG="$(git log --format=%s -n 4 | tr '\n' '/')"; echo "REF log: $REF_LOG"
cd "$FAULTS_DIR"
SEEN="$SBROOT/.seen.$$"; : > "$SEEN"
FIN=(finish-cycle alpha --outcome open --next-decision continue)
for d in $(for r in 1 2 3; do seq 0.014 0.0025 0.060; done); do
  clone_sb "$TPL" kf
  "$UMBOD_BIN" --no-color "${FIN[@]}" >/dev/null 2>&1 & pid=$!; sleep "$d"; kill -9 $pid 2>/dev/null; wait $pid 2>/dev/null; rc=$?
  [ $rc -eq 137 ] || { rm -rf "$SB"; continue; }
  sig="HEAD=$(git symbolic-ref -q --short HEAD) topicSubj=$(git log -1 --format=%s topic/alpha) mainSubj=$(git log -1 --format=%s main) tag002=$(git tag -l cycle/alpha/002 | wc -l | tr -d ' ') hashref002=$(git for-each-ref refs/umbod/cycle-hashes/alpha/002 | wc -l | tr -d ' ') git=[$(gstat)] cycle002=[$(ls __threads__/alpha/cycles/cycle-002 2>/dev/null | tr '\n' ' ')] tmp=$(find __threads__ -name '*tmp*' | wc -l | tr -d ' ') wt_state=$(grep -h '^state:' __threads__/alpha/STATUS.md) ctr=$(cat __threads__/alpha/.umbod/counter)"
  if ! grep -qxF "$sig" "$SEEN"; then
    echo "$sig" >> "$SEEN"
    echo; echo "##### delay=$d  LEFTOVER: $sig"
    SAVE="$SB"
    clone_sb "$SAVE" d1; 
    u validate; echo "  validate(HEAD=$(git symbolic-ref -q --short HEAD)): exit $U_EC $(echo "$U_OUT" | grep -E 'code:|message:' | head -2 | tr '\n' ' ' | cut -c1-200)"; u status; echo "  status: $(echo "$U_OUT" | tail -n +2 | tr -s ' ' | tr '\n' '/' | cut -c1-230)"
    u next; echo "  next(from here): $U_EC $(echo "$U_OUT" | head -2 | tr '\n' ' ' | cut -c1-120)"
    u repair alpha; echo "  repair(HEAD): exit $U_EC"; git checkout -q -f main 2>/dev/null
    u repair alpha; echo "  repair dry (main): exit $U_EC: $(echo "$U_OUT" | tail -n +2 | tr '\n' ' ' | cut -c1-120)"; B="$(state_fp)"; u repair alpha --confirm;  echo "  repair --confirm (main): exit $U_EC state-changed=$([ "$B" = "$(state_fp)" ] && echo no || echo YES)"
    u validate; echo "  validate(main): exit $U_EC"; B="$(state_fp)"; u ack alpha; echo "  ack(main): exit $U_EC $(echo "$U_OUT" | head -1 | cut -c1-140) state-changed=$([ "$B" = "$(state_fp)" ] && echo no || echo YES) status-state=$(grep -h '^state:' __threads__/alpha/STATUS.md)"; u next; echo "  next(main): $U_EC $(echo "$U_OUT" | head -2 | tr '\n' ' ' | cut -c1-120)"
    rm -rf "$SB"
    for rec in "finish-cycle alpha --outcome open --next-decision continue" "begin-cycle alpha" "begin-cycle alpha --resume" "begin-cycle alpha --abort-prior" "abort-cycle alpha"; do
      clone_sb "$SAVE" r; echo "  >> recover: umbod $rec  (HEAD=$(git symbolic-ref -q --short HEAD))"
      u $rec; echo "     exit=$U_EC $(echo "$U_OUT" | head -1 | sed "s#$SB#<SB>#g" | cut -c1-200)"
      echo -n "     END: "; end_summary | cut -c1-420; echo "     tree==REF? $([ "$(git rev-parse HEAD^{tree})" = "$REF_TREE" ] && echo yes || echo no) ; main log: $(git log --format=%s -n 4 main | tr '\n' '/')"
      rm -rf "$SB"
    done
    cd "$FAULTS_DIR"
  fi
  rm -rf "$SAVE" 2>/dev/null
done
rm -f "$SEEN"
