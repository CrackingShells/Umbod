#!/usr/bin/env bash
# manual recovery of the staged-index leftover (keep_finish_6): reset index, then re-run finish-cycle
source "$(dirname "$0")/lib.sh"
for variant in "git reset -q" "git reset -q --hard" ; do
clone_sb "$SBROOT/keep_finish_6" m; echo "=== variant: $variant ; then finish-cycle"
u finish-cycle alpha --outcome open --next-decision continue; echo "  1st finish: exit $U_EC (expected refusal)"
$variant >/dev/null 2>&1; echo "  after '$variant': git=[$(gstat)]"
u finish-cycle alpha --outcome open --next-decision continue; echo "  2nd finish: exit $U_EC $(echo "$U_OUT" | tail -2 | tr '\n' ' ' | sed "s#$SB#<SB>#g" | cut -c1-300)"
end_summary; u validate; echo "tree log main: $(git log --format=%s -n 4 main | tr '\n' '/')"; ls __threads__/alpha/cycles/cycle-002
rm -rf "$SB"; done
