#!/usr/bin/env bash
# Campaign gate for umbod-short-flags: every subcommand's --help shows exactly
# the short letters of the locked table (Gotchas in README.md), and the top-level
# help shows the three global shorts. Usage: bash help_letters.sh <umbod-binary>
# Prints one MISMATCH line per deviation; exits 1 if any, 0 otherwise.
set -u
B=${1:?usage: help_letters.sh <umbod-binary>}
rc=0
letters() { "$B" "$@" --help | grep -oE '^ +-[A-Za-z],' | tr -d ' ,-' | LC_ALL=C sort | tr -d '\n'; }
top=$(letters)
[ "$top" = "CFVhp" ] || { echo "MISMATCH top-level got=$top want=CFVhp"; rc=1; }
# Per subcommand: letters other than the propagated globals (C F p) and clap's h V.
while read -r cmd want; do
  got=$(letters "$cmd" | tr -d 'CFVhp')
  [ "$got" = "$want" ] || { echo "MISMATCH $cmd got=$got want=$want"; rc=1; }
  glob=$(letters "$cmd" | tr -cd 'CFp')
  [ "$glob" = "CFp" ] || { echo "MISMATCH $cmd globals got=$glob want=CFp"; rc=1; }
done <<'TABLE'
init A
pause A
resume A
reopen A
close A
priority A
doctor
status d
show
next e
validate
log c
search-reports t
ack A
inbox a
questions fist
answer it
diff
begin-cycle A
finish-cycle Ano
abort-cycle
ask it
inbox-ack A
list
project
discover jr
TABLE
exit $rc
