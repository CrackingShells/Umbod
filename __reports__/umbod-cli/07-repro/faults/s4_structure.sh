#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
f_del_cycle_dir() { git rm -rq -f $T/cycles/cycle-001; }
r_del_cycle_dir() { git checkout -q HEAD~1 -- $T/cycles/cycle-001; git commit --no-verify -q -m "restore cycle-001"; }
f_del_cycle_dir_wt() { chmod -R u+w $T/cycles/cycle-001; rm -rf $T/cycles/cycle-001; }
f_orphan_dir() { mkdir -p $T/cycles/cycle-005; echo "stray" > $T/cycles/cycle-005/WORKLOG.md; }
r_orphan_dir() { git rm -rq -f $T/cycles/cycle-005; git commit --no-verify -q -m "rm orphan"; }
f_orphan_dir_next() { mkdir -p $T/cycles/cycle-002; echo "stray" > $T/cycles/cycle-002/WORKLOG.md; }
f_del_topic_dir() { git rm -rq -f $T; }
r_del_topic_dir() { git checkout -q HEAD~1 -- $T; git commit --no-verify -q -m "restore topic"; }
f_rename_topic_dir() { git mv __threads__/alpha __threads__/alpha2; }
r_rename_topic_dir() { git mv __threads__/alpha2 __threads__/alpha; git commit --no-verify -q -m "rename back"; }
f_rename_topic_dir_fixed_status() { git mv __threads__/alpha __threads__/alpha2; sed -i '' 's/^topic: .*/topic: alpha2/' __threads__/alpha2/STATUS.md; }
f_del_umbod_dir() { rm -rf $T/.umbod; }
f_del_gitignore() { git rm -q -f .gitignore; }
f_stray_file() { echo "scratch" > $T/notes.txt; }
f_extra_cycle_file() { echo x > $T/cycles/cycle-001/EXTRA.md; }
f_worklog_template_unchanged() { :; }
SEL="${1:-all}"; want() { [ "$SEL" = all ] || [ "$SEL" = "$1" ]; }
want 4.1 && NO_COMMIT=1 std_report S4.1 "whole finalized cycle-001 dir deleted+committed (tag remains)" idle f_del_cycle_dir r_del_cycle_dir
want 4.1b && NO_COMMIT=1 std_report S4.1b "cycle-001 dir deleted from worktree only (rm -rf, uncommitted)" idle f_del_cycle_dir_wt ""
want 4.2 && std_report S4.2 "orphan cycle-005 dir (gap in numbering, no tag) committed" idle f_orphan_dir r_orphan_dir
want 4.2b && std_report S4.2b "orphan cycle-002 dir on main (next number, no tag) committed" idle f_orphan_dir_next ""
want 4.3 && NO_COMMIT=1 std_report S4.3 "topic dir __threads__/alpha deleted+committed (branch/tags remain)" idle f_del_topic_dir r_del_topic_dir
want 4.4 && NO_COMMIT=1 std_report S4.4 "topic dir renamed alpha -> alpha2 (STATUS.topic still alpha)" idle f_rename_topic_dir r_rename_topic_dir
want 4.4b && NO_COMMIT=1 std_report S4.4b "topic dir renamed alpha -> alpha2 and STATUS.topic edited to alpha2 (branch topic/alpha stays)" idle f_rename_topic_dir_fixed_status ""
want 4.5 && NO_COMMIT=1 std_report S4.5 ".umbod/ (ignored counter/lock dir) deleted, mid-cycle" mid f_del_umbod_dir ""
want 4.6 && NO_COMMIT=1 std_report S4.6 ".gitignore (umbod markers) deleted" idle f_del_gitignore ""
want 4.7 && std_report S4.7 "stray untracked file in topic dir (hook-committed)" idle f_stray_file ""
want 4.8 && std_report S4.8 "extra file added inside finalized cycle-001 dir" idle f_extra_cycle_file ""
