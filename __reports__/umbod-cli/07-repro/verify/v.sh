#!/usr/bin/env bash
set -u
V="${UMBOD_REPRO_WORK:-${TMPDIR:-/tmp}/umbod-repro}/verify"; mkdir -p "$V"
B=${UMBOD_BIN:?set UMBOD_BIN to the umbod binary under test}
export UMBOD_CONFIG_DIR=$V/cfg GIT_CONFIG_GLOBAL=$V/gitconfig GIT_CONFIG_SYSTEM=/dev/null NO_COLOR=1
git config --global user.name T; git config --global user.email t@t.t; git config --global init.defaultBranch main
u() { "$B" "$@" 2>&1; }
proj() { rm -rf $V/$1; mkdir -p $V/$1; cd $V/$1; git init -q; echo p > README.md; git add -A; git commit -qm init; }
cycle() { # topic  -> one full finished cycle, back on main
  git checkout -q topic/$1; u begin-cycle $1 >/dev/null
  local n; n=$(ls __threads__/$1/cycles | tail -1)
  chmod u+w __threads__/$1/cycles/$n/WORKLOG.md; echo "- real work $n" >> __threads__/$1/cycles/$n/WORKLOG.md
  u finish-cycle $1 --outcome open --next-decision "PI review" >/dev/null; echo "  finished $n rc=$?"; u ack $1 >/dev/null
}

echo "### A. tagless clone -> status / --abort-prior on a finalized cycle"
proj A; u init t >/dev/null; u ack t >/dev/null; cycle t
git tag -l; git clone -q $V/A $V/A2 --no-tags; cd $V/A2; git branch -q topic/t origin/topic/t 2>/dev/null
echo "  clone tags: [$(git tag -l)]"; sha_before=$(find __threads__/t/cycles/cycle-000 -type f -exec shasum {} \; | shasum | cut -c1-10)
u validate | tail -1; u status | grep -iE "unsealed|resume|abort" | head -3
git checkout -q topic/t; u begin-cycle t --abort-prior | tail -3; echo "  rc=$?"
echo "  cycle-000 files now:"; ls __threads__/t/cycles/cycle-000 2>&1 | sed 's/^/    /'; git status --short | head -5 | sed 's/^/    /'

echo "### B. pause commit sweeps unrelated staged file"
proj Bp; u init t >/dev/null; u ack t >/dev/null
echo draft > draft.md; git add draft.md; u pause t >/dev/null; echo "  files in pause commit:"; git show --stat --format=%s HEAD | sed 's/^/    /'

echo "### C. one broken STATUS bricks other topics"
proj C; u init t1 >/dev/null; u init t2 >/dev/null; echo garbage > __threads__/t1/STATUS.md
u inbox --append hello t2 | head -2; u status | head -2

echo "### D. concurrent asks"
proj D; u init t >/dev/null; u ack t >/dev/null; git checkout -q topic/t; u begin-cycle t >/dev/null
for i in $(seq 1 12); do "$B" ask "question $i" --topic t >/dev/null 2>&1 & done; wait
echo "  Q headers: $(grep -c '^## Q-' __threads__/t/QUESTIONS.md)  distinct ids: $(grep -o '^## Q-[0-9]*' __threads__/t/QUESTIONS.md | sort -u | wc -l)"
u validate | tail -1
