#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
tmpl_idle; clone_sb "$T_IDLE" v; sed -i '' 's/^stall_threshold: .*/stall_threshold: 0/' __threads__/alpha/STATUS.md; git commit --no-verify -qam fault
u repair alpha; echo "dry exit $U_EC"; echo "$U_OUT" | sed "s#$SB#<SB>#g"; u repair alpha --confirm; echo "confirm exit $U_EC"; echo "$U_OUT" | sed "s#$SB#<SB>#g"; u validate --fix --confirm; echo "validate --fix --confirm exit $U_EC"; echo "$U_OUT" | sed "s#$SB#<SB>#g" | head -8
