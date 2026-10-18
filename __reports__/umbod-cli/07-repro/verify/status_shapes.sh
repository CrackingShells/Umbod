#!/usr/bin/env bash
# usage: repro.sh BIN WORKDIR
set -u
BIN=$1; W=$2
rm -rf "$W"; mkdir -p "$W"
mk() { # name status_content
  local d="$W/$1"; mkdir -p "$d/__threads__/t"
  git -C "$d" init -q -b main; git -C "$d" -c user.name=x -c user.email=x@x commit -q --allow-empty -m init
  printf '%b' "$2" > "$d/__threads__/t/STATUS.md"
  printf '# Brief\n\nb\n' > "$d/__threads__/t/INTENT.md"
  printf '# Inbox\n' > "$d/__threads__/t/INBOX.md"
  printf '# Questions\n' > "$d/__threads__/t/QUESTIONS.md"
}
run() {
  local d="$W/$1"; local f="$d/__threads__/t/STATUS.md"
  local before; before=$(shasum "$f" | cut -c1-12)
  echo "=== case: $1"
  "$BIN" --directory "$d" repair t --confirm --json 2>&1 | tr -d '\n' | cut -c1-400; echo; echo "exit=${PIPESTATUS[0]}"
  local after; after=$(shasum "$f" | cut -c1-12)
  [ "$before" = "$after" ] && echo "STATUS.md: UNCHANGED" || echo "STATUS.md: CHANGED"
  "$BIN" --directory "$d" validate >/dev/null 2>&1; echo "validate-after exit=$?"
}
mk no-frontmatter   'just a body\nno fence\n'
mk missing-optional '---\ntopic: t\nstate: active\n---\nbody\n'
mk missing-state    '---\ntopic: t\npriority: normal\nreview_cadence: per-cycle\nstall_threshold: 3\n---\nbody\n'
mk bad-state-enum   '---\ntopic: t\nstate: banana\npriority: normal\nreview_cadence: per-cycle\nstall_threshold: 3\n---\nbody\n'
mk unclosed-fence   '---\ntopic: t\nstate: active\nbody\n'
for c in no-frontmatter missing-optional missing-state bad-state-enum unclosed-fence; do run $c; done
