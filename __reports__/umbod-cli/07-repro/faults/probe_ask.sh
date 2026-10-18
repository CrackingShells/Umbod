#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
realistic_project askp inprogress || exit 1
u ask -t alpha --hard "Should we use method A or B?"; echo "ec=$U_EC $U_OUT"
u ask -t alpha "Soft question?"; echo "ec=$U_EC $U_OUT"
cat __threads__/alpha/QUESTIONS.md; git status --short; git log --oneline -n 3
