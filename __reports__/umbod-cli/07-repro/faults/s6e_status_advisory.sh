#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
tmpl_idle; clone_sb "$T_IDLE" v; git tag -d cycle/alpha/001 >/dev/null
echo "deleted tag:"; u status; echo "$U_OUT"; u show alpha; echo "$U_OUT" | grep -i -E 'orphan|cycle|note' | head -5
cd "$FAULTS_DIR"; tmpl_mid; clone_sb "$T_MID" v
echo "legit in-progress cycle (no fault), from main:"; git checkout -q main; u status; echo "$U_OUT"
