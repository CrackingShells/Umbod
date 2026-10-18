#!/usr/bin/env bash
# 5: two simultaneous begin-cycle / finish-cycle on the same topic; classify outcomes over N trials
source "$(dirname "$0")/lib.sh"
N="${N:-25}"; OD="$(mktemp -d "$SBROOT/.od.XXXX")"
hdr "S5.1 two concurrent begin-cycle on same topic ($N trials)"
realistic_project tplC || exit 1; git checkout -q topic/alpha; TPL="$SB"; cd "$FAULTS_DIR"
OUTS="$SBROOT/.conc.$$"; : > "$OUTS"
for i in $(seq 1 $N); do
  clone_sb "$TPL" c
  ( "$UMBOD_BIN" --no-color begin-cycle alpha > $OD/a.out 2>&1; echo $? > $OD/a.ec ) &
  ( "$UMBOD_BIN" --no-color begin-cycle alpha > $OD/b.out 2>&1; echo $? > $OD/b.ec ) &
  wait
  ea=$(cat $OD/a.ec); eb=$(cat $OD/b.ec)
  ma=$(head -1 $OD/a.out | sed "s#$SB#<SB>#g" | cut -c1-90); mb=$(head -1 $OD/b.out | sed "s#$SB#<SB>#g" | cut -c1-90)
  u validate; v=$U_EC
  cyc="$(ls __threads__/alpha/cycles | tr '\n' ' ')"; snaps="$(git for-each-ref refs/umbod/snapshots/alpha --format='%(refname:short)' | sed 's#umbod/snapshots/alpha/##'|tr '\n' ' ')"
  # can the cycle then be finished normally?
  worklog_write alpha "post-concurrency" 2>/dev/null; git add -A >/dev/null 2>&1; git commit --no-verify --no-gpg-sign -q -m wip >/dev/null 2>&1
  u finish-cycle alpha --outcome open --next-decision go; fin=$U_EC
  echo "ec=($ea,$eb) a=[$ma] b=[$mb] | cycles=[$cyc] snaps=[$snaps] validate=$v | then finish=$fin $(echo "$U_OUT" | head -1 | cut -c1-80) | endgit=[$(gstat|cut -c1-60)] $(headinfo | cut -c1-30)" >> "$OUTS"
  rm -rf "$SB"; cd "$FAULTS_DIR"
done
sed -E "s/\([0-9a-f]{40}\)/(HASH)/g" "$OUTS" | sort | uniq -c | sort -rn
rm -f "$OUTS"

hdr "S5.2 two concurrent finish-cycle on same topic ($N trials)"
realistic_project tplC2 inprogress || exit 1; TPL="$SB"; cd "$FAULTS_DIR"
OUTS="$SBROOT/.conc2.$$"; : > "$OUTS"
for i in $(seq 1 $N); do
  clone_sb "$TPL" c
  ( "$UMBOD_BIN" --no-color finish-cycle alpha --outcome open --next-decision go > $OD/a.out 2>&1; echo $? > $OD/a.ec ) &
  ( "$UMBOD_BIN" --no-color finish-cycle alpha --outcome open --next-decision go > $OD/b.out 2>&1; echo $? > $OD/b.ec ) &
  wait
  ea=$(cat $OD/a.ec); eb=$(cat $OD/b.ec)
  ma=$(head -1 $OD/a.out | sed "s#$SB#<SB>#g" | cut -c1-80); mb=$(head -1 $OD/b.out | sed "s#$SB#<SB>#g" | cut -c1-80)
  u validate; v=$U_EC
  echo "ec=($ea,$eb) a=[$ma] b=[$mb] | tags=[$(git tag|tr '\n' ' ')] ctr=$(cat __threads__/alpha/.umbod/counter) merges_on_main=$(git log --merges --format=%s main | grep -c 'cycle-002') validate=$v $(headinfo | cut -c1-30) git=[$(gstat|cut -c1-60)]" >> "$OUTS"
  rm -rf "$SB"; cd "$FAULTS_DIR"
done
sed -E "s/\([0-9a-f]{40}\)/(HASH)/g" "$OUTS" | sort | uniq -c | sort -rn
rm -f "$OUTS"

hdr "S5.3 second session follows the E_REFUSED advice while first session is mid-cycle"
realistic_project tplC3 || exit 1; git checkout -q topic/alpha; TPL="$SB"; cd "$FAULTS_DIR"
for mode in "--resume" "--abort-prior"; do
  clone_sb "$TPL" c; u begin-cycle alpha; echo "  session A: begin-cycle exit=$U_EC"
  worklog_write alpha "SESSION-A uncommitted narrative that must not be lost"
  one "B: begin-cycle" begin-cycle alpha
  one "B: begin-cycle $mode" begin-cycle alpha $mode
  echo "  A's uncommitted worklog line survives? $(grep -c 'SESSION-A' __threads__/alpha/cycles/cycle-002/WORKLOG.md 2>/dev/null || echo 'WORKLOG gone')"
  cd "$FAULTS_DIR"
done
rm -rf "$OD"
