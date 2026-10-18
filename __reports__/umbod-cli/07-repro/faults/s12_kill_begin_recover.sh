#!/usr/bin/env bash
# 1d: kill begin-cycle at fine delays, group by leftover state signature, then try each recovery path
# and CONTINUE the cycle to finish-cycle, to see whether the recovered state is equivalent to a clean one.
source "$(dirname "$0")/lib.sh"
hdr "S1.2b begin-cycle SIGKILL fine sweep + recovery + continue"
realistic_project tplB || exit 1; git checkout -q topic/alpha; TPL="$SB"
# reference: clean begin + finish
clone_sb "$TPL" ref; u begin-cycle alpha; echo "REFERENCE clean begin: ec=$U_EC"; end_summary; echo -n "REFERENCE finish: "; finish_flow; end_summary
cd "$FAULTS_DIR"
SEEN="$SBROOT/.seen.$$"; : > "$SEEN"
for d in $(seq 0.012 0.002 0.045); do
  clone_sb "$TPL" kb
  "$UMBOD_BIN" --no-color begin-cycle alpha >/dev/null 2>&1 & pid=$!; sleep "$d"; kill -9 $pid 2>/dev/null; wait $pid 2>/dev/null; rc=$?
  [ $rc -eq 137 ] || { rm -rf "$SB"; continue; }
  sig="head=$(git rev-parse --short HEAD) cycles=[$(ls __threads__/alpha/cycles | tr '\n' ' ')] snaps=[$(git for-each-ref refs/umbod/snapshots --format='%(refname:short)' | sed 's#umbod/snapshots/alpha/##' | tr '\n' ' ')] git=[$(gstat)] wt_state=$(grep -h '^state:' __threads__/alpha/STATUS.md) tmp=$(ls -a __threads__/alpha | grep -c 'tmp')"
  if ! grep -qxF "$sig" "$SEEN"; then
    echo "$sig" >> "$SEEN"
    echo; echo "##### delay=$d  LEFTOVER: $sig"
    SAVE="$SB"
    clone_sb "$SAVE" d1; u validate; echo "  validate: exit $U_EC"; u status; echo "  status: $(echo "$U_OUT" | tail -n +2 | tr -s ' ' | tr '\n' '/' | cut -c1-200)"
    u repair alpha; echo "  repair (HEAD=topic/alpha): exit $U_EC"; git checkout -q -f main 2>/dev/null; u repair alpha --confirm; echo "  repair --confirm (main): exit $U_EC: $(echo "$U_OUT" | tr '\n' ' ' | cut -c1-120) ; state $(headinfo | cut -c1-30) git=[$(gstat)]"
    rm -rf "$SB"
    for rec in "begin-cycle alpha" "begin-cycle alpha --resume" "begin-cycle alpha --abort-prior" "abort-cycle alpha"; do
      clone_sb "$SAVE" r; echo "  >> recover: umbod $rec"
      u $rec; echo "     rec exit=$U_EC $(echo "$U_OUT" | head -1 | sed "s#$SB#<SB>#g" | cut -c1-150)"
      if [[ "$rec" == abort* ]]; then u begin-cycle alpha; echo "     then begin-cycle exit=$U_EC"; fi
      echo "     after-recovery: $(gstat)"; echo -n "     "; finish_flow; echo -n "     "; end_summary
      rm -rf "$SB"
    done
    cd "$FAULTS_DIR"
  fi
  rm -rf "$SAVE" 2>/dev/null
done
rm -f "$SEEN"
