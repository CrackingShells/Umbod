#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
f_q_trunc() { printf '# Questions\n' > $T/QUESTIONS.md; }
r_q_trunc() { git checkout -q HEAD~1 -- $T/QUESTIONS.md; git commit --no-verify -q -m "restore Q"; }
f_q_noanswer() { sed -i '' '/^\*answer:\*$/{x;s/^/x/;/^x$/{x;d;};x;}' $T/QUESTIONS.md; }   # drop FIRST answer line
f_q_dup() { cat >> $T/QUESTIONS.md <<'X'

## Q-001 Duplicate id
*asked: cycle-002*
*priority: soft*
*answer:*
X
}
f_q_markers() { printf '<<<<<<< HEAD\n## Q-003 from main\n*asked: cycle-002*\n*priority: hard*\n*answer:*\n=======\n## Q-003 from topic\n>>>>>>> topic/alpha\n' >> $T/QUESTIONS.md; }
f_q_hdr() { sed -i '' 's/^## Q-001/##Q-001/' $T/QUESTIONS.md; }
f_q_prio() { sed -i '' 's/^\*priority: hard\*/*priority: urgent*/' $T/QUESTIONS.md; }
f_q_answered_hand() { sed -i '' '0,/^\*answer:\*$/s//*answer:* Use method A (hand-typed, not via umbod answer)/' $T/QUESTIONS.md; }
SEL="${1:-all}"; want() { [ "$SEL" = all ] || [ "$SEL" = "$1" ]; }
want 2.4b && SKIP_WORKER=0 std_report S2.4b "QUESTIONS.md truncated to header while Q-001 (hard) + Q-002 open" q f_q_trunc r_q_trunc
want 2.5e && std_report S2.5e "QUESTIONS.md: first '*answer:*' line deleted by hand (Q-001)" q f_q_noanswer ""
want 2.5f && std_report S2.5f "QUESTIONS.md: duplicate Q-001 id appended" q f_q_dup ""
want 2.5g && std_report S2.5g "QUESTIONS.md: conflict markers + a Q-003 appended" q f_q_markers ""
want 2.5h && std_report S2.5h "QUESTIONS.md: header mangled '##Q-001' (no space)" q f_q_hdr ""
want 2.5i && std_report S2.5i "QUESTIONS.md: priority value garbage" q f_q_prio ""
want 2.5j && std_report S2.5j "QUESTIONS.md: Q-001 answered by hand-typing text after *answer:*" q f_q_answered_hand ""
want 0q && SKIP_WORKER=0 NO_COMMIT=1 std_report S0q "CONTROL: blocked-on-questions topic, no fault (does begin-cycle gate on needs-pi-review / open hard Q?)" q true ""
