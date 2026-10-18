#!/usr/bin/env bash
# Is there ANY STATUS fault that `repair` / `validate --fix` actually repairs?
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
tmpl_idle
try() { local name="$1"; shift
  clone_sb "$T_IDLE" v; "$@"; git commit --no-verify -qam fault >/dev/null 2>&1
  u validate; local v0=$U_EC; local codes; codes="$(echo "$U_OUT" | grep -E 'code:|message:' | sed 's/^ *//' | head -2 | tr '\n' ' ' | sed "s#$SB#<SB>#g" | cut -c1-200)"
  u repair alpha --confirm; local rc=$U_EC; local first; first="$(echo "$U_OUT" | sed -n 2p | cut -c1-80)"
  u validate; local v1=$U_EC
  printf '%-38s validate=%s [%s] | repair exit=%s "%s" | validate after=%s | STATUS now: %s\n' "$name" $v0 "$codes" $rc "$first" $v1 "$(head -8 $T/STATUS.md | tr '\n' '|' | cut -c1-110)"
  cd "$FAULTS_DIR"; }
try "stall_threshold: 0"            sed -i '' 's/^stall_threshold: .*/stall_threshold: 0/' $T/STATUS.md
try "priority: bogus"               sed -i '' 's/^priority: .*/priority: bogus/' $T/STATUS.md
try "review_cadence: bogus"         sed -i '' 's/^review_cadence: .*/review_cadence: whenever/' $T/STATUS.md
try "unknown extra field"           sed -i '' 's/^priority: .*/priority: normal\nmood: grumpy/' $T/STATUS.md
try "state line removed"            sed -i '' '/^state:/d' $T/STATUS.md
try "closing fence removed"         sed -i '' '0,/^---$/!{/^---$/d;}' $T/STATUS.md
try "proposed_resolution: maybe"    sed -i '' 's/^proposed_resolution: .*/proposed_resolution: maybe/' $T/STATUS.md
try "topic line removed"            sed -i '' '/^topic:/d' $T/STATUS.md
try "tab-indented yaml key"         sed -i '' 's/^priority:/\tpriority:/' $T/STATUS.md
