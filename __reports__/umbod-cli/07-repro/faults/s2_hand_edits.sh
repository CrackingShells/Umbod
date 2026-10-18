#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
f_status_nofm()   { printf 'alpha: STATUS body only, frontmatter deleted\n' > $T/STATUS.md; }
r_status_nofm()   { git checkout -q HEAD~1 -- $T/STATUS.md; git commit --no-verify -q -m "restore STATUS"; }
f_status_badstate() { sed -i '' 's/^state: .*/state: frobnicating/' $T/STATUS.md; }
r_status_badstate() { git checkout -q HEAD~1 -- $T/STATUS.md; git commit --no-verify -q -m "restore STATUS"; }
f_status_missing_opt() { sed -i '' '/^priority:/d;/^stall_threshold:/d' $T/STATUS.md; }
f_status_topic_drift() { sed -i '' 's/^topic: .*/topic: beta/' $T/STATUS.md; }
r_status_topic_drift() { sed -i '' 's/^topic: .*/topic: alpha/' $T/STATUS.md; git commit --no-verify -qam "fix topic"; }
f_intent_del()    { git rm -q -f $T/INTENT.md 2>/dev/null || rm -f $T/INTENT.md; }
r_intent_del()    { git checkout -q HEAD~1 -- $T/INTENT.md; git commit --no-verify -q -m "restore INTENT"; }
f_questions_trunc() { : > $T/QUESTIONS.md; }
r_questions_trunc() { printf '# Questions\n' > $T/QUESTIONS.md; git commit --no-verify -qam "restore header"; }
f_questions_malformed() { printf '# Questions\n\n## Q1\nthis is not the expected entry shape *answer: \nrandom ### junk\n' > $T/QUESTIONS.md; }
r_questions_malformed() { git checkout -q HEAD~1 -- $T/QUESTIONS.md; git commit --no-verify -q -m "restore Q"; }
f_questions_del() { rm -f $T/QUESTIONS.md; }
f_inbox_del() { rm -f $T/INBOX.md; }
f_status_del() { rm -f $T/STATUS.md; }
f_finalized_edit() { chmod u+w $T/cycles/cycle-001/WORKLOG.md; echo "tampered after seal" >> $T/cycles/cycle-001/WORKLOG.md; }
r_finalized_edit() { git checkout -q HEAD~1 -- $T/cycles/cycle-001/WORKLOG.md; git commit --no-verify -q -m "restore worklog"; }
f_handoff_edit() { chmod u+w $T/cycles/cycle-000/HANDOFF.md; sed -i '' 's/^outcome: .*/outcome: proposed-resolution/' $T/cycles/cycle-000/HANDOFF.md; }
r_handoff_edit() { git checkout -q HEAD~1 -- $T/cycles/cycle-000/HANDOFF.md; git commit --no-verify -q -m "restore handoff"; }
SEL="${1:-all}"; want() { [ "$SEL" = all ] || [ "$SEL" = "$1" ]; }
want 2.1 && std_report S2.1 "STATUS.md frontmatter deleted (committed --no-verify)" idle f_status_nofm r_status_nofm
want 2.2 && std_report S2.2 "STATUS state: invalid enum value" idle f_status_badstate r_status_badstate
want 2.2b && std_report S2.2b "STATUS missing optional fields (priority, stall_threshold)" idle f_status_missing_opt ""
want 2.2c && std_report S2.2c "STATUS topic field drifted (topic: beta)" idle f_status_topic_drift r_status_topic_drift
want 2.3 && std_report S2.3 "INTENT.md deleted" idle f_intent_del r_intent_del
want 2.4 && std_report S2.4 "QUESTIONS.md truncated to empty" idle f_questions_trunc r_questions_trunc
want 2.5 && std_report S2.5 "QUESTIONS.md malformed entry" idle f_questions_malformed r_questions_malformed
want 2.5b && std_report S2.5b "QUESTIONS.md deleted" idle f_questions_del ""
want 2.5c && std_report S2.5c "INBOX.md deleted" idle f_inbox_del ""
want 2.5d && std_report S2.5d "STATUS.md deleted entirely" idle f_status_del ""
want 2.6 && std_report S2.6 "edit inside finalized cycle-001 WORKLOG (sealed, tagged)" idle f_finalized_edit r_finalized_edit
want 2.7 && std_report S2.7 "edit inside finalized cycle-000 HANDOFF (outcome flipped)" idle f_handoff_edit r_handoff_edit
