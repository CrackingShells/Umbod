#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
realistic_project baseline inprogress || exit 1
echo "--- tree"; find __threads__ -type f | sort; git log --oneline --all --graph | head -30; headinfo
PROBE_LINES=30
detect_and_repair alpha
