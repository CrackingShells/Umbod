#!/usr/bin/env bash
# S7: registry faults (UMBOD_CONFIG_DIR pinned inside sandbox) + S8: kill PI `ack` mid-way
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
hdr "S7 registry: project dir deleted / moved / registry file corrupted (UMBOD_CONFIG_DIR=$SBROOT-local, never the real ~/.config)"
tmpl_idle; clone_sb "$T_IDLE" r; PROJ="$SB"; echo "  registry dir: $UMBOD_CONFIG_DIR (HOME=$HOME)"
one add project --add "$PROJ" demo --confirm
one list list
mv "$PROJ" "$PROJ.moved"; cd "$SBROOT"; export UMBOD_CONFIG_DIR="$PROJ.moved/.config/umbod"; export HOME="$PROJ.moved/.home"
echo "  -- project directory MOVED"; SB="$PROJ.moved"; one list list; one status-project status --project demo; one validate-project validate --project demo
one doctor-project doctor --project demo
echo "  -- reassign:"; one reassign project demo --reassign "$PROJ.moved" --confirm; one status-project status --project demo
echo "  -- registry file corrupted"; printf '[[project\nname = "demo"\npath = \n' > "$UMBOD_CONFIG_DIR/projects.toml"; one list list; one project-list project; one status-project status --project demo
echo "  -- registry file deleted"; rm -f "$UMBOD_CONFIG_DIR/projects.toml"; one list list; one status-project status --project demo
cd "$FAULTS_DIR"

hdr "S8 kill PI 'ack' (idle topic needing ack: after a finished cycle) at fine delays"
realistic_project tplA; git checkout -q topic/alpha; u begin-cycle alpha; worklog_write alpha w; git add -A; git commit --no-verify -q -m w; u finish-cycle alpha --outcome open --next-decision go; echo "  template state: $(grep ^state: $T/STATUS.md) $(headinfo | cut -c1-30)"; TPL="$SB"; cd "$FAULTS_DIR"
SEEN="$SBROOT/.seena.$$"; : > "$SEEN"
for d in $(for r in 1 2 3; do seq 0.010 0.002 0.050; done); do
  clone_sb "$TPL" ka; "$UMBOD_BIN" --no-color ack alpha >/dev/null 2>&1 & pid=$!; sleep "$d"; kill -9 $pid 2>/dev/null; wait $pid 2>/dev/null; rc=$?
  [ $rc -eq 137 ] || { rm -rf "$SB"; continue; }
  sig="head=$(git log -1 --format=%s | cut -c1-30) git=[$(gstat)] wt=$(grep -h '^state:' $T/STATUS.md) tmp=$(find $T -name '*tmp*' | wc -l | tr -d ' ') locks=$(find .git -name '*.lock'|wc -l|tr -d ' ')"
  if ! grep -qxF "$sig" "$SEEN"; then echo "$sig" >> "$SEEN"; echo "  leftover: $sig"
    ONE_LINES=1 one validate validate; one status status; one next next; one repair repair alpha --confirm; one ack-again ack alpha; echo "  after ack-again: wt=$(grep -h '^state:' $T/STATUS.md) git=[$(gstat)] validate=$( u validate; echo $U_EC)"; fi
  cd "$FAULTS_DIR"; rm -rf "$SB"
done; rm -f "$SEEN"
