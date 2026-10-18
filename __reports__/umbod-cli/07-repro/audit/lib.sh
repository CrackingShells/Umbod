export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null NO_COLOR=1
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@x GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@x
export UMBOD_CONFIG_DIR=${UMBOD_REPRO_WORK:-${TMPDIR:-/tmp}/umbod-repro}/audit/cfg
U=${UMBOD_BIN:?set UMBOD_BIN to the umbod binary under test}
A=${UMBOD_REPRO_WORK:-${TMPDIR:-/tmp}/umbod-repro}/audit
# Never run in the caller's cwd: every scenario creates files and commits.
mkdir -p "$A" && cd "$A" || exit 1
mk() { # name
  rm -rf $A/$1; mkdir -p $A/$1; cd $A/$1; git init -q -b main; echo r>README.md; git add .; git commit -qm init
  mkdir -p __threads__/alpha; cd __threads__/alpha
  printf -- '---\ntopic: alpha\nstate: active\npriority: normal\nreview_cadence: per-cycle\nstall_threshold: 3\n---\nbody\n' > STATUS.md
  printf '# Brief\n\nreal brief\n' > INTENT.md; printf '# Inbox\n' > INBOX.md; printf '# Questions\n' > QUESTIONS.md
  cd ../..; git add -A; git commit -qm scaffold; }
