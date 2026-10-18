#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha; OD="$(mktemp -d "$SBROOT/.od.XXXX")"
realistic_project tplC4 inprogress || exit 1; TPL="$SB"; cd "$FAULTS_DIR"
found=0
for i in $(seq 1 40); do
  clone_sb "$TPL" c
  ( "$UMBOD_BIN" --no-color finish-cycle alpha --outcome open --next-decision go > $OD/a.out 2>&1; echo $? > $OD/a.ec ) &
  ( "$UMBOD_BIN" --no-color finish-cycle alpha --outcome open --next-decision go > $OD/b.out 2>&1; echo $? > $OD/b.ec ) &
  wait
  if [ "$(git tag -l cycle/alpha/002 | wc -l | tr -d ' ')" = 0 ]; then
    found=1; echo "trial $i: BOTH failed ec=($(cat $OD/a.ec),$(cat $OD/b.ec)); A: $(head -1 $OD/a.out | sed "s#$SB#<SB>#g" | cut -c1-120) ; B: $(head -1 $OD/b.out| sed "s#$SB#<SB>#g" | cut -c1-120)"
    echo "  state: $(headinfo | cut -c1-80) git=[$(gstat)] ctr=$(cat $T/.umbod/counter) cycle002=[$(ls $T/cycles/cycle-002 | tr '\n' ' ')]"
    one validate validate; one status status
    one finish-retry finish-cycle alpha --outcome open --next-decision go
    echo "  END: $(headinfo | cut -c1-100) validate=$( u validate; echo $U_EC) git=[$(gstat)] ctr=$(cat $T/.umbod/counter) stall=$(u status; echo "$U_OUT" | tail -1 | awk '{print $NF}')"
    break
  fi
  rm -rf "$SB"; cd "$FAULTS_DIR"
done
[ $found = 0 ] && echo "no both-failed state in 40 trials"
rm -rf "$OD"
# manual recovery attempt on the both-failed state
if [ $found = 1 ]; then echo "  -- manual recovery: git checkout -- STATUS.md ; finish-cycle"; git checkout -- $T/STATUS.md; one finish-retry2 finish-cycle alpha --outcome open --next-decision go; echo "  END2: $(headinfo | cut -c1-100) validate=$( u validate; echo $U_EC) git=[$(gstat)] $(u status; echo "$U_OUT" | tail -1 | tr -s ' ')"; fi
