#!/usr/bin/env bash
# S1.1d follow-up: which manual recovery works after tag-creation failure in finish-cycle?
source "$(dirname "$0")/lib.sh"
T=__threads__/alpha
FIN=(finish-cycle alpha --outcome open --next-decision go)
mk() { tmpl_mid; clone_sb "$T_MID" s; chmod 555 .git/refs/tags/cycle/alpha; u "${FIN[@]}"; chmod 755 .git/refs/tags/cycle/alpha; echo "  fault made: first finish exit=$U_EC; $(headinfo | cut -c1-90) git=[$(gstat)] close-commit-on-topic=$(git log -1 --format=%s topic/alpha)"; }
hdr "A: git checkout -- . ; finish-cycle"; mk; git checkout -q -- . ; one finish-retry "${FIN[@]}"; echo "  END validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-100) git=[$(gstat)] main=$(git log -1 --format=%s main)"; cd "$FAULTS_DIR"
hdr "B: finish-cycle --no-tag (documented crash recovery)"; mk; one finish-notag "${FIN[@]}" --no-tag; echo "  END validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-100) git=[$(gstat)] main=$(git log -1 --format=%s main)"; cd "$FAULTS_DIR"
hdr "C: manual git tag cycle/alpha/002 <close commit>; finish-cycle (re-run safe path)"; mk; git tag cycle/alpha/002 topic/alpha; one finish-retry "${FIN[@]}"; echo "  END validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-100) git=[$(gstat)] main=$(git log -1 --format=%s main)"; cd "$FAULTS_DIR"
hdr "D: begin-cycle --resume (what status advisory would suggest)"; mk; one begin-resume begin-cycle alpha --resume;  echo "  END validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-100) git=[$(gstat)]"; one finish-after-resume "${FIN[@]}"; cd "$FAULTS_DIR"
hdr "E: abort-cycle (refuse tagged? tag absent)"; mk; one abort-cycle abort-cycle alpha;  echo "  END validate=$( u validate; echo $U_EC) $(headinfo | cut -c1-100) git=[$(gstat)] topic head=$(git log -1 --format=%s topic/alpha)"; one begin-cycle begin-cycle alpha; cd "$FAULTS_DIR"
