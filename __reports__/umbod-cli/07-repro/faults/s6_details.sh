#!/usr/bin/env bash
# targeted follow-ups to pin down specific behaviours
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
SEL="${1:-all}"; want() { [ "$SEL" = all ] || [ "$SEL" = "$1" ]; }
fin() { finish-cycle alpha --outcome open --next-decision go; }

if want a; then hdr "D-a: deleted tag cycle/alpha/001 -> the advice 'begin-cycle --resume / --abort-prior'"
  for mode in "" "--resume" "--abort-prior"; do
    tmpl_idle; clone_sb "$T_IDLE" d; git tag -d cycle/alpha/001 >/dev/null
    one "begin-cycle $mode" begin-cycle alpha $mode
    echo "  cycles=[$(ls $T/cycles | tr '\n' ' ')] cycle-001 files=[$(ls $T/cycles/cycle-001 2>/dev/null | tr '\n' ' ')] validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-90)"
    if [ "$mode" = "--abort-prior" ]; then echo "  cycle-001 in HEAD tree? $(git ls-tree -r --name-only HEAD | grep -c cycle-001) files; in main? $(git ls-tree -r --name-only main | grep -c cycle-001)"; fi
    if [ "$mode" = "--resume" ]; then ls -l $T/cycles/cycle-001 | sed 's/^/    /'; worklog_write alpha "appended into SEALED cycle-001 via resume" 2>&1 | head -2; git add -A; git commit --no-verify -q -m wip; one finish-cycle finish-cycle alpha --outcome open --next-decision go; echo "  tags=[$(git tag|tr '\n' ' ')] validate=$( u validate; echo $U_EC)"; fi
    cd "$FAULTS_DIR"; done; fi

if want b; then hdr "D-b: finalized cycle-001 dir deleted+committed on main, then normal worker flow: does the deletion propagate silently?"
  tmpl_idle; clone_sb "$T_IDLE" d; git rm -rq -f $T/cycles/cycle-001; git commit --no-verify -q -m "rm cycle-001"
  one validate validate
  one begin-cycle begin-cycle alpha; echo "  after begin: cycle dirs=[$(ls $T/cycles | tr '\n' ' ')] validate=$( u validate; echo $U_EC) tag001=$(git tag -l cycle/alpha/001)"
  worklog_write alpha x; git add -A; git commit --no-verify -q -m wip; one finish-cycle finish-cycle alpha --outcome open --next-decision go
  echo "  final: cycle dirs on main=[$(git ls-tree -r --name-only main | grep -o 'cycle-00[0-9]' | sort -u | tr '\n' ' ')] validate=$( u validate; echo $U_EC)"; cd "$FAULTS_DIR"; fi

if want c; then hdr "D-c: topic dir renamed alpha->alpha2 (committed). PI/worker use the new name"
  tmpl_idle; clone_sb "$T_IDLE" d; git mv $T ${T}2; git commit --no-verify -q -m "rename dir"
  one list-status status; one begin-cycle-alpha2 begin-cycle alpha2; git branch --format='%(refname:short)' | tr '\n' ' '; echo; one begin-cycle-alpha begin-cycle alpha
  echo "  STATUS.topic in alpha2: $(grep '^topic:' ${T}2/STATUS.md 2>/dev/null)  validate=$( u validate; echo $U_EC)"; cd "$FAULTS_DIR"; fi

if want d; then hdr "D-d: STATUS.topic drifted (topic: beta) in committed STATUS"
  tmpl_idle; clone_sb "$T_IDLE" d; sed -i '' 's/^topic: .*/topic: beta/' $T/STATUS.md; git commit --no-verify -qam drift; grep '^topic' $T/STATUS.md
  one validate validate; one validate-fix-dry validate --fix; one status status; one show show alpha; cd "$FAULTS_DIR"; fi

if want e; then hdr "D-e: finish-cycle after fault: snapshot ref deleted / all refs/umbod deleted / .umbod deleted"
  for f in snap allrefs umbod; do
    tmpl_mid; clone_sb "$T_MID" d
    case $f in snap) git update-ref -d refs/umbod/snapshots/alpha/002;; allrefs) for r in $(git for-each-ref --format='%(refname)' refs/umbod); do git update-ref -d $r; done;; umbod) rm -rf $T/.umbod;; esac
    echo "  -- fault=$f"; one finish-cycle finish-cycle alpha --outcome open --next-decision go
    echo "  tags=[$(git tag|tr '\n' ' ')] validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-70) hashrefs=[$(git for-each-ref refs/umbod/cycle-hashes --format='%(refname:short)' | sed 's#umbod/cycle-hashes/alpha/##'|tr '\n' ' ')]"; cd "$FAULTS_DIR"; done; fi

if want f; then hdr "D-f: full repair output when violations are outside repair scope (hash drift) and when STATUS has no fence"
  tmpl_idle; clone_sb "$T_IDLE" d; chmod u+w $T/cycles/cycle-001/WORKLOG.md; echo tamper >> $T/cycles/cycle-001/WORKLOG.md; git commit --no-verify -qam tamper
  u repair alpha; echo "--- repair (dry), exit $U_EC"; echo "$U_OUT" | sed "s#$SB#<SB>#g"
  u repair alpha --confirm; echo "--- repair --confirm, exit $U_EC"; echo "$U_OUT" | sed "s#$SB#<SB>#g"
  u repair alpha --json --confirm; echo "--- repair --json --confirm: $U_OUT" | sed "s#$SB#<SB>#g" | cut -c1-400
  cd "$FAULTS_DIR"; clone_sb "$T_IDLE" d; printf 'no frontmatter\n' > $T/STATUS.md; git commit --no-verify -qam nofm
  u repair alpha --confirm; echo "--- STATUS no fence: repair --confirm exit $U_EC"; echo "$U_OUT" | sed "s#$SB#<SB>#g"; u repair alpha --json --confirm;  echo "$U_OUT" | sed "s#$SB#<SB>#g" | cut -c1-500
  u validate --fix --confirm; echo "--- validate --fix --confirm exit $U_EC"; echo "$U_OUT" | sed "s#$SB#<SB>#g"; cd "$FAULTS_DIR"; fi

if want g; then hdr "D-g: topic/alpha branch deleted; run begin-cycle from main directly"
  tmpl_idle; clone_sb "$T_IDLE" d; git branch -D topic/alpha >/dev/null
  one next next; one begin-cycle begin-cycle alpha; echo "  $(headinfo | cut -c1-120) cycles=[$(ls $T/cycles | tr '\n' ' ')]"
  worklog_write alpha x 2>/dev/null; git add -A; git commit --no-verify -q -m wip 2>/dev/null; one finish-cycle finish-cycle alpha --outcome open --next-decision go; echo "  validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-110)"; cd "$FAULTS_DIR"; fi

if want h; then hdr "D-h: INTENT.md deleted (committed on main) -> repair --confirm -> begin-cycle from main"
  tmpl_idle; clone_sb "$T_IDLE" d; git rm -q -f $T/INTENT.md; git commit --no-verify -q -m "rm intent"
  echo "  original INTENT in HEAD~1: $(git show HEAD~1:$T/INTENT.md | head -3 | tr '\n' '|')"
  one repair-confirm repair alpha --confirm; one validate validate; echo "  placeholder: $(cat $T/INTENT.md | tr '\n' '|')"
  one begin-cycle-from-main begin-cycle alpha; echo "  $(headinfo | cut -c1-100) git=[$(gstat)]"
  git add -A; git commit --no-verify -q -m "commit placeholder" 2>/dev/null; git checkout -q topic/alpha 2>&1 | head -1; one begin-cycle-after-commit begin-cycle alpha
  echo "  INTENT.md now (placeholder overwrote topic's real brief?): $(cat $T/INTENT.md | tr '\n' '|')"; cd "$FAULTS_DIR"; fi
