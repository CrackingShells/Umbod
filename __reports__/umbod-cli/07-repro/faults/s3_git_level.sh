#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
# --- conflict markers via a botched merge: PI edits STATUS on main, topic edits same line; merge topic into main by hand
mk_conflict() { # $1 = file ; $2 = mode: leave-merge | commit-markers
  local file="$1"
  git checkout -q topic/alpha
  if [ "$file" = STATUS.md ]; then sed -i '' 's/^priority: .*/priority: high/' $T/STATUS.md; else printf '\n## Q1 from topic\nsomething\n' >> $T/$file; fi
  git commit --no-verify -qam "topic edit"
  git checkout -q main
  if [ "$file" = STATUS.md ]; then sed -i '' 's/^priority: .*/priority: low/' $T/STATUS.md; else printf '\n## Q1 from main\nother\n' >> $T/$file; fi
  git commit --no-verify -qam "main edit"
  git merge --no-edit topic/alpha >/dev/null 2>&1 || true
  if [ "$2" = commit-markers ]; then git add -A; git commit --no-verify --no-gpg-sign -q --no-edit; fi
}
f_conf_status_leave()   { mk_conflict STATUS.md leave-merge; }
f_conf_status_commit()  { mk_conflict STATUS.md commit-markers; }
f_conf_q_leave()        { mk_conflict QUESTIONS.md leave-merge; }
f_conf_q_commit()       { mk_conflict QUESTIONS.md commit-markers; }
r_conf_status_leave()   { git merge --abort; }
r_conf_status_commit()  { sed -i '' '/^<<<<<<<\|^=======\|^>>>>>>>/d' $T/STATUS.md; sed -i '' '0,/^priority: low/{/^priority: low/d;}' $T/STATUS.md 2>/dev/null; git commit --no-verify -qam "resolve"; }
f_deltag()   { git tag -d cycle/alpha/001 >/dev/null; }
r_deltag()   { git tag cycle/alpha/001 "$(git log --format=%H --grep='close cycle-001' -n1 topic/alpha)"; }
f_deltag_mid() { git tag -d cycle/alpha/001 >/dev/null; }
f_delbranch() { git branch -D topic/alpha >/dev/null; }
r_delbranch() { git branch topic/alpha "$(git log --format=%H -n1 main)"; }
f_wrongbranch() { git checkout -q -b feature/other; echo x > other.txt; git add other.txt; git commit --no-verify -qm "other"; }
r_wrongbranch() { git checkout -q main; }
f_detached() { git checkout -q --detach; }
r_detached() { git checkout -q main; }
f_del_snapshot() { git update-ref -d refs/umbod/snapshots/alpha/002; }
f_del_hashref() { git update-ref -d refs/umbod/cycle-hashes/alpha/000; }
f_del_allumbod_refs() { for r in $(git for-each-ref --format='%(refname)' refs/umbod); do git update-ref -d $r; done; }
f_del_hook() { rm -f .git/hooks/pre-commit; }
f_ahead_main_untagged() { # main has merge commits but tag removed + dir present  (like 3.2 but also mid)
  git tag -d cycle/alpha/000 >/dev/null; git tag -d cycle/alpha/001 >/dev/null; }
SEL="${1:-all}"; want() { [ "$SEL" = all ] || [ "$SEL" = "$1" ]; }
want 3.1a && SKIP_WORKER=0 NO_COMMIT=1 std_report S3.1a "botched merge topic->main: conflict markers in STATUS.md, merge left IN PROGRESS (MERGE_HEAD, uncommitted)" idle f_conf_status_leave r_conf_status_leave
want 3.1b && NO_COMMIT=1 std_report S3.1b "conflict markers COMMITTED (--no-verify) into STATUS.md" idle f_conf_status_commit ""
want 3.1c && NO_COMMIT=1 std_report S3.1c "botched merge: conflict markers in QUESTIONS.md left in progress" idle f_conf_q_leave ""
want 3.1d && NO_COMMIT=1 std_report S3.1d "conflict markers COMMITTED into QUESTIONS.md" idle f_conf_q_commit ""
want 3.2 && NO_COMMIT=1 std_report S3.2 "cycle tag cycle/alpha/001 deleted (idle topic)" idle f_deltag r_deltag
want 3.3 && NO_COMMIT=1 std_report S3.3 "topic branch topic/alpha deleted" idle f_delbranch r_delbranch
want 3.4 && NO_COMMIT=1 std_report S3.4 "HEAD on wrong branch (feature/other)" idle f_wrongbranch r_wrongbranch
want 3.5 && NO_COMMIT=1 std_report S3.5 "detached HEAD on main's tip" idle f_detached r_detached
want 3.6 && NO_COMMIT=1 std_report S3.6 "snapshot ref refs/umbod/snapshots/alpha/002 deleted, cycle-002 in progress" mid f_del_snapshot ""
want 3.7 && NO_COMMIT=1 std_report S3.7 "cycle-hash ref refs/umbod/cycle-hashes/alpha/000 deleted" idle f_del_hashref ""
want 3.8 && NO_COMMIT=1 std_report S3.8 "all refs/umbod/* deleted (mid-cycle)" mid f_del_allumbod_refs ""
want 3.9 && NO_COMMIT=1 std_report S3.9 "pre-commit hook deleted" idle f_del_hook ""
