#!/usr/bin/env bash
# usage: try_on_kept.sh <keepdir-name> "<umbod args>" ...   (each arg-string run on a fresh clone)
source "$(dirname "$0")/lib.sh"
KEEP="$SBROOT/$1"; shift
for cmd in "$@"; do
  clone_sb "$KEEP" t; echo "=== $(basename $KEEP): umbod $cmd"; echo "  before: $(headinfo | cut -c1-70) git=[$(gstat)]"
  u $cmd; echo "  exit $U_EC"; echo "$U_OUT" | sed "s#$SB#<SB>#g" | cut -c1-500 | head -${LINES_MAX:-6} | sed 's/^/  | /'
  echo "  after: $(headinfo | cut -c1-70) git=[$(gstat)]"; ls .git | grep -i lock | sed 's/^/  LOCKFILE: /'; find .git -name '*.lock' | sed 's/^/  LOCKFILE: /'
  rm -rf "$SB"
done
