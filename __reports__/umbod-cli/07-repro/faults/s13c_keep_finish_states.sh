#!/usr/bin/env bash
# helper: reproduce & KEEP the distinct finish-cycle kill leftovers into sandboxes/keep_finish_<tag>
source "$(dirname "$0")/lib.sh"
realistic_project tplF inprogress || exit 1; TPL="$SB"; cd "$FAULTS_DIR"
rm -rf "$SBROOT"/keep_finish_*; SEEN="$SBROOT/.seenk.$$"; : > "$SEEN"
for d in $(for r in 1 2 3 4; do seq 0.014 0.0025 0.060; done); do
  clone_sb "$TPL" kf
  "$UMBOD_BIN" --no-color finish-cycle alpha --outcome open --next-decision continue >/dev/null 2>&1 & pid=$!; sleep "$d"; kill -9 $pid 2>/dev/null; wait $pid 2>/dev/null; rc=$?
  [ $rc -eq 137 ] || { rm -rf "$SB"; continue; }
  sig="topic=$(git log -1 --format=%s topic/alpha|cut -c1-12) main=$(git log -1 --format=%s main|cut -c1-12) tag=$(git tag -l cycle/alpha/002|wc -l|tr -d ' ') hr=$(git for-each-ref refs/umbod/cycle-hashes/alpha/002|wc -l|tr -d ' ') git=$(gstat) f=$(ls __threads__/alpha/cycles/cycle-002|tr '\n' ,) tmp=$(find __threads__ -name '*tmp*'|wc -l|tr -d ' ') st=$(grep -h '^state:' __threads__/alpha/STATUS.md) locks=$(find .git -name '*.lock' | tr '\n' ,)"
  if ! grep -qxF "$sig" "$SEEN"; then echo "$sig" >> "$SEEN"; n=$(wc -l < "$SEEN" | tr -d ' '); cp -R "$SB" "$SBROOT/keep_finish_$n"; echo "keep_finish_$n: $sig"; fi
  cd "$FAULTS_DIR"; rm -rf "$SB"
done
rm -f "$SEEN"
