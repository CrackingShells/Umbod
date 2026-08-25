#!/usr/bin/env bash
# tests/e2e/lib.sh — shared helpers for the CLI-level scenario harness.
#
# Sourced by every scenario script (never executed directly). Every
# scenario drives the COMPILED `umbod` binary as a subprocess across a
# multi-command session in a throwaway git sandbox, then inspects the
# real on-disk repository state (index, HEAD, worktree) with plain
# `git`. That is the whole point of this harness: 923 in-process Rust
# tests call library functions directly and can hold a warm in-process
# `Repository`/index cache that a fresh `umbod` process per command
# never can, so none of them can observe index staleness that persists
# only *across process boundaries*. This harness can.
#
# Two known defects this harness is built to surface (see
# tests/e2e/04_scope_discipline.sh and tests/e2e/05_phantom_dirty_gate.sh
# for the authored-red reproductions):
#
#   Defect A ("phantom-dirty index"): `umbod ack` commits correctly but
#   leaves the on-disk git index holding each PI file's PRE-commit
#   blob. `git status` then reports `MM` on a file whose worktree
#   content is byte-identical to the new HEAD: index != HEAD,
#   worktree != index, worktree == HEAD. `assert_three_hash` (below)
#   is the diagnostic that makes this decomposition visible instead of
#   collapsing it into a bare "not clean" verdict.
#
#   Defect B ("scope-discipline leak"): `begin-cycle`'s commit builds
#   its tree from the LIVE on-disk index rather than the specific paths
#   it means to commit, so any unrelated file a PI/worker `git add`-ed
#   but never named to `umbod` gets swept into the protocol commit too.
#
# Determinism (all mandatory, per the harness contract):
#   - `set -euo pipefail` everywhere.
#   - GIT_CONFIG_GLOBAL / GIT_CONFIG_SYSTEM neutralised to /dev/null so
#     the developer's own global config (init.defaultBranch,
#     commit.gpgsign, core.hooksPath, aliases, ...) cannot change a
#     result. Neutralisation only fills in a DEFAULT: if a caller has
#     already exported GIT_CONFIG_GLOBAL/SYSTEM before sourcing this
#     file, that value wins. This is deliberate — it is exactly how the
#     hostile-config proof works (export GIT_CONFIG_GLOBAL to a file
#     containing `init.defaultBranch=trunk` and `commit.gpgsign=true`,
#     then re-run a scenario and confirm it still passes because every
#     `git init` call is `-b main` explicit and every seed commit is
#     `--no-gpg-sign` explicit — robustness comes from the scenario's
#     own explicit flags, not merely from the neutralisation default).
#   - NO_COLOR=1 plus an explicit `--no-color` on every `umbod`
#     invocation, so no assertion ever depends on the ANSI canon.
#   - No network, no `dirtree-rdm` dependency: every fixture is a plain
#     file the scenario writes itself.
#   - UMBOD_CONFIG_DIR is pinned under the sandbox itself (set by
#     `new_sandbox`, below), so no scenario can ever read from or write
#     to the developer's real `~/.config/umbod/projects.toml`. `config::
#     config_dir` takes `UMBOD_CONFIG_DIR` verbatim as the directory that
#     directly holds `projects.toml` (no `/umbod` suffix appended), so
#     this harness points it at `$SANDBOX_DIR/.config/umbod` — mirroring
#     the real default shape (`~/.config/umbod`) one level down inside
#     the sandbox, purely for readability when a failed run is left on
#     disk for post-mortem.
#
# Hook note (read before adding any scenario step): `umbod init`
# installs a `.git/hooks/pre-commit` that execs `umbod validate`.
# umbod's OWN commits (ack, begin-cycle, finish-cycle, priority, ...)
# go through libgit2 directly and never invoke that hook at all. The
# hook only fires on a MANUAL `git commit` (or an operation that
# creates one, e.g. a non-fast-forward `git merge`). None of the five
# scenarios in this harness perform one: every manual `git` command
# used (`init`, `add`, `checkout`, `status`, `diff`, `ls-tree`,
# `hash-object`, `ls-files`, `rev-parse`) never commits, and the one
# `git merge` used (04_scope_discipline.sh) is always a fast-forward by
# construction (topic/<slug> is strictly behind main at that point), so
# git creates no merge commit and the hook never runs. Consequently no
# scenario here needs the PATH-shim / `--no-verify` treatment that
# `tests/precommit_e2e.rs` uses for its hook-specific tests — there is
# simply no manual commit in this harness for the hook to intercept. If
# a future scenario ever adds one, decide `--no-verify` vs. PATH-shim
# at that call site and say which and why, per this same comment style.

set -euo pipefail

export GIT_CONFIG_GLOBAL="${GIT_CONFIG_GLOBAL:-/dev/null}"
export GIT_CONFIG_SYSTEM="${GIT_CONFIG_SYSTEM:-/dev/null}"
export NO_COLOR=1

# ---------------------------------------------------------------------------
# Binary resolution
# ---------------------------------------------------------------------------

# resolve_umbod_bin <path-to-umbod-binary>
#
# Scenario scripts call this with their own "$1" BEFORE new_sandbox,
# because new_sandbox `cd`s into a fresh tempdir and a relative binary
# path would silently break afterwards. Resolves to an absolute path
# and verifies the binary is present and executable.
resolve_umbod_bin() {
    local given="${1:?resolve_umbod_bin: missing binary path argument}"
    case "$given" in
        /*) UMBOD_BIN="$given" ;;
        *) UMBOD_BIN="$(cd "$(dirname "$given")" && pwd)/$(basename "$given")" ;;
    esac
    if [[ ! -x "$UMBOD_BIN" ]]; then
        echo "FATAL: umbod binary not found or not executable at: $UMBOD_BIN" >&2
        exit 1
    fi
    export UMBOD_BIN
}

# ---------------------------------------------------------------------------
# Pass/fail bookkeeping
# ---------------------------------------------------------------------------

PASS_COUNT=0
FAIL_COUNT=0

pass() {
    PASS_COUNT=$((PASS_COUNT + 1))
    echo "  [pass] $1"
}

# record_fail <message>
#
# Every assertion in this file fails FAST: the first violated
# invariant exits the script immediately (status 1), so a failure
# names the exact command that broke the invariant rather than being
# buried under later, unrelated output. This is deliberate per the
# harness contract ("assert after every single command, not just at
# the end, so a failure names the command that dirtied the repo").
record_fail() {
    FAIL_COUNT=$((FAIL_COUNT + 1))
    echo "  [FAIL] $1" >&2
    exit 1
}

# summary
#
# Call at the very end of a scenario that reached the end without a
# record_fail firing. Exit 0 only if nothing failed (record_fail's own
# `exit 1` already short-circuits any earlier failure, so reaching here
# means FAIL_COUNT is necessarily 0 — the explicit check is defensive).
summary() {
    echo "---"
    echo "SUMMARY: $PASS_COUNT passed, $FAIL_COUNT failed"
    if [[ "$FAIL_COUNT" -gt 0 ]]; then
        exit 1
    fi
    exit 0
}

# ---------------------------------------------------------------------------
# Sandbox lifecycle
# ---------------------------------------------------------------------------

SANDBOX_DIR=""

# cleanup — registered via `trap cleanup EXIT` by new_sandbox.
#
# On a clean (status 0) exit, removes the sandbox. On any nonzero exit
# (i.e. any record_fail fired, or an unguarded command failed under
# `set -e`), the sandbox is left on disk and its path is printed so a
# human can inspect it post-mortem. `$SANDBOX_DIR` is always inside
# `$TMPDIR`/mktemp's default temp root because new_sandbox creates it
# with `mktemp -d`, never with a literal `/tmp` path — this is what the
# "no sandbox directories leak outside \$TMPDIR" gate is checking.
cleanup() {
    local status=$?
    if [[ "$status" -ne 0 ]]; then
        echo "FAILURE (exit $status): sandbox left for post-mortem at: $SANDBOX_DIR" >&2
    else
        [[ -n "$SANDBOX_DIR" && -d "$SANDBOX_DIR" ]] && rm -rf "$SANDBOX_DIR"
    fi
}

# new_sandbox
#
# Creates a fresh `mktemp -d` git repo, pins a throwaway committer
# identity, seeds one commit on `main`, `cd`s into it, and registers
# `cleanup` on EXIT. Requires UMBOD_BIN already resolved (see
# resolve_umbod_bin) since callers need an absolute binary path once
# we've `cd`d away from the invocation directory.
#
# `-b main` is explicit so a hostile `init.defaultBranch` cannot change
# the branch name a scenario expects. The seed commit passes
# `--no-gpg-sign` explicitly so a hostile `commit.gpgsign=true` cannot
# block it — this is test-fixture plumbing for a disposable sandbox
# repo the scenario itself creates and destroys, not a real commit to
# tracked history, and it is exactly what the hostile-config proof
# (GIT_CONFIG_GLOBAL pointed at a file with defaultBranch=trunk and
# gpgsign=true) exercises: `umbod`'s own commits go through libgit2 and
# never consult gpgsign at all, so once the sandbox exists, only this
# one manual `git commit` needs the explicit override.
#
# Also pins `UMBOD_CONFIG_DIR` to `$SANDBOX_DIR/.config/umbod` —
# alongside the GIT_CONFIG_GLOBAL/NO_COLOR isolation exported at the
# top of this file — so a `project`/`discover` scenario's registry
# reads and writes (`~/.config/umbod/projects.toml` un-isolated) can
# never touch the developer's real config directory, and so each
# sandbox gets its own private registry that cleans up with everything
# else on a clean exit.
new_sandbox() {
    SANDBOX_DIR="$(mktemp -d "${TMPDIR:-/tmp}/umbod-e2e.XXXXXX")"
    trap cleanup EXIT
    cd "$SANDBOX_DIR"
    git init -q -b main
    git config user.name "umbod-e2e"
    git config user.email "umbod-e2e@invalid.local"
    echo "# seed" > README.md
    git add README.md
    git commit --no-gpg-sign -q -m "seed"
    export SANDBOX_DIR
    export UMBOD_CONFIG_DIR="$SANDBOX_DIR/.config/umbod"
    echo "sandbox: $SANDBOX_DIR"
}

# ---------------------------------------------------------------------------
# umbod invocation wrapper
# ---------------------------------------------------------------------------

UMBOD_STDOUT=""
UMBOD_STDERR=""
UMBOD_EXIT=0

# _run_umbod_raw <args...> — internal. Invokes $UMBOD_BIN with
# --no-color prepended, captures stdout/stderr/exit into the UMBOD_*
# globals above, and never triggers `set -e` itself (the caller decides
# what a given exit code means).
_run_umbod_raw() {
    local out err ec
    out="$(mktemp)"
    err="$(mktemp)"
    set +e
    "$UMBOD_BIN" --no-color "$@" >"$out" 2>"$err"
    ec=$?
    set -e
    UMBOD_STDOUT="$(cat "$out")"
    UMBOD_STDERR="$(cat "$err")"
    UMBOD_EXIT="$ec"
    rm -f "$out" "$err"
}

# run_umbod <args...>
#
# Invoke `umbod <args...>`, asserting exit 0. On failure, prints the
# full stdout+stderr (a bare "exit code 1" is useless for debugging a
# multi-command session) and fails the scenario.
run_umbod() {
    _run_umbod_raw "$@"
    if [[ "$UMBOD_EXIT" -ne 0 ]]; then
        echo "    stdout: $UMBOD_STDOUT" >&2
        echo "    stderr: $UMBOD_STDERR" >&2
        record_fail "run_umbod umbod $* — expected exit 0, got $UMBOD_EXIT"
    fi
    pass "run_umbod umbod $*"
}

# run_umbod_expect_fail <args...>
#
# Invoke `umbod <args...>`, asserting a NONZERO exit (a refusal). Used
# by scenarios that need to prove a command is correctly rejected
# (e.g. `reopen` without `--confirm`).
run_umbod_expect_fail() {
    _run_umbod_raw "$@"
    if [[ "$UMBOD_EXIT" -eq 0 ]]; then
        echo "    stdout: $UMBOD_STDOUT" >&2
        record_fail "run_umbod_expect_fail umbod $* — expected nonzero exit, got 0"
    fi
    pass "run_umbod_expect_fail umbod $* (exit $UMBOD_EXIT)"
}

# ---------------------------------------------------------------------------
# Three-hash diagnostic
# ---------------------------------------------------------------------------

# _print_three_hash_diagnostic <path> — internal, never fails by
# itself. Prints (to stderr) the index / HEAD / worktree blob triple
# for <path> plus its three pairwise equalities and a one-line
# diagnosis. This is the decomposition that distinguishes:
#   - a phantom-stale index (Defect A): HEAD == worktree, index differs
#   - a genuine unstaged edit: index == HEAD, only worktree differs
#   - a real conflict/divergence: all three differ
# A bare `assert!(status.is_empty())`-style check reports a count and
# explains nothing; this prints the evidence needed to tell the three
# cases apart at a glance.
_print_three_hash_diagnostic() {
    local path="$1" idx="" head="" wt=""
    idx="$(git ls-files -s -- "$path" 2>/dev/null | awk '{print $2}')"
    if git rev-parse --verify -q HEAD >/dev/null 2>&1; then
        head="$(git rev-parse "HEAD:$path" 2>/dev/null || true)"
    fi
    if [[ -f "$path" ]]; then
        wt="$(git hash-object -- "$path" 2>/dev/null || true)"
    fi
    echo "    --- three-hash triple: $path ---" >&2
    echo "    index    (git ls-files -s)      = ${idx:-<absent>}" >&2
    echo "    HEAD     (git rev-parse HEAD:.) = ${head:-<absent>}" >&2
    echo "    worktree (git hash-object)      = ${wt:-<absent>}" >&2
    echo "    index == HEAD?      $([[ -n "$idx" && "$idx" == "$head" ]] && echo yes || echo NO)" >&2
    echo "    HEAD == worktree?   $([[ -n "$head" && "$head" == "$wt" ]] && echo yes || echo NO)" >&2
    echo "    index == worktree?  $([[ -n "$idx" && "$idx" == "$wt" ]] && echo yes || echo NO)" >&2
    if [[ -n "$idx" && -n "$head" && -n "$wt" && "$idx" == "$head" && "$head" == "$wt" ]]; then
        echo "    DIAGNOSIS: fully consistent." >&2
    elif [[ -n "$head" && "$head" == "$wt" && "$idx" != "$head" ]]; then
        echo "    DIAGNOSIS: phantom-stale index (Defect A) — HEAD == worktree, but the on-disk index still holds a DIFFERENT (pre-commit) blob." >&2
    elif [[ -n "$idx" && "$idx" == "$head" && "$idx" != "$wt" ]]; then
        echo "    DIAGNOSIS: genuine unstaged edit — index and HEAD agree; only the worktree has changed since." >&2
    else
        echo "    DIAGNOSIS: index, HEAD, and worktree all diverge from one another." >&2
    fi
}

# assert_three_hash <path> [label]
#
# Fails unless `git ls-files -s <path>` (index), `git rev-parse
# HEAD:<path>` (HEAD), and `git hash-object <path>` (worktree) are all
# equal. Skips (as a pass) paths that do not exist — some PI files are
# legitimately absent in a given scenario. On failure, prints the full
# diagnostic triple via `_print_three_hash_diagnostic`.
assert_three_hash() {
    local path="$1" label="${2:-$path}"
    if [[ ! -e "$path" ]]; then
        pass "assert_three_hash: $label (absent, skipped)"
        return 0
    fi
    local idx head wt
    idx="$(git ls-files -s -- "$path" | awk '{print $2}')"
    head="$(git rev-parse "HEAD:$path" 2>/dev/null || true)"
    wt="$(git hash-object -- "$path")"
    if [[ -n "$idx" && "$idx" == "$head" && "$head" == "$wt" ]]; then
        pass "assert_three_hash: $label (index == HEAD == worktree == ${wt:0:12}…)"
        return 0
    fi
    echo "  [FAIL] assert_three_hash: $label — three-hash triple diverges" >&2
    _print_three_hash_diagnostic "$path"
    record_fail "assert_three_hash: $label"
}

# assert_all_pi_files_consistent <topic>
#
# Runs assert_three_hash over the four canonical PI files under
# __threads__/<topic>/, skipping any that are absent.
assert_all_pi_files_consistent() {
    local topic="$1" base="__threads__/$1" f
    for f in STATUS.md INTENT.md INBOX.md QUESTIONS.md; do
        assert_three_hash "$base/$f" "$topic/$f"
    done
}

# ---------------------------------------------------------------------------
# Cleanliness
# ---------------------------------------------------------------------------

# assert_clean <label>
#
# Fails unless `git status --porcelain` is empty. On failure, prints
# the full porcelain output AND, for every path it names, the
# three-hash diagnostic — so a bare "not clean" verdict always comes
# with the decomposition needed to tell a phantom-stale index apart
# from a genuine edit, without a scenario needing to remember to call
# assert_three_hash separately.
assert_clean() {
    local label="${1:-assert_clean}"
    local porcelain
    porcelain="$(git status --porcelain)"
    if [[ -z "$porcelain" ]]; then
        pass "assert_clean: $label"
        return 0
    fi
    echo "  [FAIL] assert_clean: $label — repository is not clean:" >&2
    echo "$porcelain" | sed 's/^/    /' >&2
    local line path
    while IFS= read -r line; do
        [[ -z "$line" ]] && continue
        path="${line:3}"
        _print_three_hash_diagnostic "$path"
    done <<< "$porcelain"
    record_fail "assert_clean: $label"
}

# ---------------------------------------------------------------------------
# Tree / index content assertions
# ---------------------------------------------------------------------------

# assert_not_in_tree <commit-ish> <path>
#
# Fails if <path> IS present in <commit-ish>'s tree. This is the
# defining assertion of Defect B (04_scope_discipline.sh): an unrelated
# file that was `git add`-ed but never named to `umbod` must never end
# up inside a protocol commit's tree.
assert_not_in_tree() {
    local commitish="$1" path="$2"
    local hit
    hit="$(git ls-tree -r --name-only "$commitish" -- "$path" 2>/dev/null || true)"
    if [[ -n "$hit" ]]; then
        echo "  [FAIL] assert_not_in_tree: $path IS PRESENT in ${commitish}'s tree:" >&2
        git ls-tree -r "$commitish" -- "$path" | sed 's/^/    /' >&2
        record_fail "assert_not_in_tree: $path present in $commitish (scope-discipline leak)"
    fi
    pass "assert_not_in_tree: $path absent from $commitish"
}

# assert_staged <path> <expected-blob-or-content>
#
# Fails unless <path> has an index entry (`git ls-files -s`) whose
# blob matches <expected>. <expected> may be a 40-char lowercase hex
# SHA-1 blob id (compared directly) or literal content (hashed the
# same way `git hash-object` would, via `git hash-object --stdin`).
# Used to prove an unrelated pre-staged file survives a protocol
# commit UNCOMMITTED — the companion half of assert_not_in_tree.
assert_staged() {
    local path="$1" expected="$2" expected_blob idx
    if [[ "$expected" =~ ^[0-9a-f]{40}$ ]]; then
        expected_blob="$expected"
    else
        expected_blob="$(printf '%s' "$expected" | git hash-object --stdin)"
    fi
    idx="$(git ls-files -s -- "$path" | awk '{print $2}')"
    if [[ -z "$idx" ]]; then
        record_fail "assert_staged: $path has no index entry at all"
    fi
    if [[ "$idx" != "$expected_blob" ]]; then
        echo "  [FAIL] assert_staged: $path index blob $idx != expected $expected_blob" >&2
        record_fail "assert_staged: $path"
    fi
    pass "assert_staged: $path (blob ${idx:0:12}…)"
}
