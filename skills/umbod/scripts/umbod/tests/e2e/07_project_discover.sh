#!/usr/bin/env bash
# tests/e2e/07_project_discover.sh — `umbod project` + `umbod discover`
# end-to-end, plus the Project API's defining SEAM: a root-consuming
# command (`status`) reached via `--project NAME` from a cwd that is
# nowhere near the registered project root.
#
# The handler leaves (`tests/cmd_project.rs`, `tests/cmd_discover.rs`,
# `tests/cmd_root_resolution.rs`) already cover this surface
# in-process, spawning the binary once per assertion against a scratch
# `UMBOD_CONFIG_DIR`. What none of them exercise is a MULTI-STEP
# session against the SAME on-disk registry file across several fresh
# `umbod` processes in a row — preview vs `--confirm` actually agreeing
# on disk, a later mutation seeing an earlier one's persisted state, and
# `--project` resolving a root from a cwd that has never been anywhere
# near it. That is this harness's whole reason to exist (see lib.sh's
# header): in-process tests can hold a warm `ProjectRegistry` the real
# CLI never does.
#
# All fixture project roots are plain git repos nested under
# $SANDBOX_DIR (via make_git_repo, below) so `new_sandbox`'s existing
# cleanup-on-success / leave-for-post-mortem-on-failure trap covers
# them too — no fixture ever needs its own teardown.
#
# `UMBOD_CONFIG_DIR` isolation (this scenario's reason for existing
# alongside 01-06): pinned by `new_sandbox` itself as of the
# "isolate UMBOD_CONFIG_DIR in the e2e sandbox" commit, so every
# `project`/`discover` registry read and write below is scoped to
# $SANDBOX_DIR/.config/umbod and can never touch a real
# ~/.config/umbod/projects.toml.

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=./lib.sh
source "$SCRIPT_DIR/lib.sh"

resolve_umbod_bin "${1:-target/release/umbod}"
new_sandbox

# make_git_repo <dir> — create a throwaway seeded git repo at <dir>,
# suitable as a `project --add`/`discover` target or a `--project`
# root. Mirrors new_sandbox's own seeding (same explicit `-b main` /
# `--no-gpg-sign` reasoning: a disposable fixture repo, never real
# tracked history) without re-entering new_sandbox itself (which would
# reset $SANDBOX_DIR and its trap).
#
# Also creates an empty `__threads__/` so the repo passes
# `ProjectRegistry::add`/`::reassign`'s validation (the path must look
# like an umbod project, not just exist) — this fixture is deliberately
# "already `umbod init`-able" rather than "already has a topic",
# leaving the SEAM test below free to prove `umbod init` (run via
# `--project` from an unrelated cwd) still scaffolds the actual TOPIC
# directory under the registered root.
make_git_repo() {
    local dir="$1"
    mkdir -p "$dir"
    (
        cd "$dir"
        git init -q -b main
        git config user.name "umbod-e2e"
        git config user.email "umbod-e2e@invalid.local"
        mkdir -p __threads__
        echo "# seed" > README.md
        git add README.md
        git commit --no-gpg-sign -q -m "seed"
    )
}

REGISTRY="$UMBOD_CONFIG_DIR/projects.toml"

# ---------------------------------------------------------------------------
# `project --add`: preview (no write) vs `--confirm` (persists)
# ---------------------------------------------------------------------------

PROJECT_A_DIR="$SANDBOX_DIR/project-a"
make_git_repo "$PROJECT_A_DIR"

run_umbod project widget --add "$PROJECT_A_DIR" --json
preview_add="$UMBOD_STDOUT"
if ! grep -q '"dry_run": true' <<< "$preview_add"; then
    echo "    project --add (no --confirm): $preview_add" >&2
    record_fail "expected dry_run=true when --confirm is absent"
fi
if [[ -e "$REGISTRY" ]]; then
    record_fail "project --add preview (no --confirm) must not create $REGISTRY at all"
fi
pass "project widget --add (no --confirm): previewed, registry file not yet created"

run_umbod project widget --add "$PROJECT_A_DIR" --confirm --json
confirmed_add="$UMBOD_STDOUT"
if ! grep -q '"dry_run": false' <<< "$confirmed_add"; then
    echo "    project --add --confirm: $confirmed_add" >&2
    record_fail "expected dry_run=false with --confirm"
fi
if [[ ! -e "$REGISTRY" ]]; then
    record_fail "project --add --confirm must persist $REGISTRY"
fi
if ! grep -q "widget" "$REGISTRY" || ! grep -qF "$PROJECT_A_DIR" "$REGISTRY"; then
    echo "    $REGISTRY:" >&2
    cat "$REGISTRY" >&2
    record_fail "expected projects.toml to register widget -> $PROJECT_A_DIR"
fi
pass "project widget --add --confirm: persisted to $REGISTRY"

# ---------------------------------------------------------------------------
# `project` list and `project <name>` show
# ---------------------------------------------------------------------------

run_umbod project --json
list_after_add="$UMBOD_STDOUT"
if ! grep -q '"name": *"widget"' <<< "$list_after_add"; then
    echo "    project (list): $list_after_add" >&2
    record_fail "expected widget in 'project' list output"
fi
pass "project (list): shows widget"

run_umbod project widget --json
show_widget="$UMBOD_STDOUT"
if ! grep -qF "$PROJECT_A_DIR" <<< "$show_widget"; then
    echo "    project widget (show): $show_widget" >&2
    record_fail "expected widget's registered path in 'project widget' show output"
fi
pass "project widget (show): shows its registered path"

# ---------------------------------------------------------------------------
# `--rename` / `--reassign` / `--remove` with `--confirm`
# ---------------------------------------------------------------------------

run_umbod project widget --rename widget2 --confirm --json
run_umbod project --json
list_after_rename="$UMBOD_STDOUT"
if grep -q '"name": *"widget"[,}]' <<< "$list_after_rename"; then
    echo "    project (list) after rename: $list_after_rename" >&2
    record_fail "old name 'widget' must be gone after --rename"
fi
if ! grep -q '"name": *"widget2"' <<< "$list_after_rename"; then
    echo "    project (list) after rename: $list_after_rename" >&2
    record_fail "expected 'widget2' after --rename"
fi
pass "project widget --rename widget2 --confirm: widget -> widget2"

PROJECT_A_MOVED_DIR="$SANDBOX_DIR/project-a-moved"
make_git_repo "$PROJECT_A_MOVED_DIR"
run_umbod project widget2 --reassign "$PROJECT_A_MOVED_DIR" --confirm --json
run_umbod project widget2 --json
show_after_reassign="$UMBOD_STDOUT"
if ! grep -qF "$PROJECT_A_MOVED_DIR" <<< "$show_after_reassign"; then
    echo "    project widget2 (show) after reassign: $show_after_reassign" >&2
    record_fail "expected widget2's path to be $PROJECT_A_MOVED_DIR after --reassign"
fi
if grep -qF "$PROJECT_A_DIR/README.md" <<< "$show_after_reassign"; then
    record_fail "widget2's old path must not still appear after --reassign"
fi
pass "project widget2 --reassign --confirm: path repointed"

run_umbod project widget2 --remove --confirm --json
run_umbod project --json
list_after_remove="$UMBOD_STDOUT"
if grep -q '"name": *"widget2"' <<< "$list_after_remove"; then
    echo "    project (list) after remove: $list_after_remove" >&2
    record_fail "widget2 must be gone after --remove --confirm"
fi
pass "project widget2 --remove --confirm: gone from the registry"

# ---------------------------------------------------------------------------
# Duplicate-add and missing-name mutation: both must refuse (exit != 0)
# ---------------------------------------------------------------------------

PROJECT_B_DIR="$SANDBOX_DIR/project-b"
make_git_repo "$PROJECT_B_DIR"
run_umbod project alpha --add "$PROJECT_A_DIR" --confirm
run_registry_before_dup="$(cat "$REGISTRY")"

run_umbod_expect_fail project alpha --add "$PROJECT_B_DIR" --confirm
if [[ "$UMBOD_EXIT" -ne 3 ]]; then
    record_fail "duplicate 'project alpha --add' a second time: expected exit 3 (E_CONFLICT), got $UMBOD_EXIT"
fi
if ! grep -q "E_CONFLICT" <<< "$UMBOD_STDERR"; then
    echo "    stderr: $UMBOD_STDERR" >&2
    record_fail "duplicate 'project alpha --add': expected E_CONFLICT on stderr"
fi
registry_after_dup="$(cat "$REGISTRY")"
if [[ "$run_registry_before_dup" != "$registry_after_dup" ]]; then
    echo "    before: $run_registry_before_dup" >&2
    echo "    after:  $registry_after_dup" >&2
    record_fail "refused duplicate add must be a true no-op on the registry file"
fi
pass "project alpha --add (duplicate name): E_CONFLICT, exit 3, registry untouched"

run_umbod_expect_fail project --remove --confirm
if [[ "$UMBOD_EXIT" -ne 8 ]]; then
    record_fail "'project --remove' with no NAME: expected exit 8 (E_ARGUMENT), got $UMBOD_EXIT"
fi
if ! grep -q "E_ARGUMENT" <<< "$UMBOD_STDERR"; then
    echo "    stderr: $UMBOD_STDERR" >&2
    record_fail "'project --remove' with no NAME: expected E_ARGUMENT on stderr"
fi
pass "project --remove (missing NAME): E_ARGUMENT, exit 8"

# ---------------------------------------------------------------------------
# `discover`: two __threads__-bearing dirs + one plain dir, ± --recursive.
# Only under --confirm does the right set actually register.
# ---------------------------------------------------------------------------

DISCOVER_ROOT="$SANDBOX_DIR/discover-tree"
mkdir -p "$DISCOVER_ROOT/proj-x/__threads__"
mkdir -p "$DISCOVER_ROOT/plain-dir"
mkdir -p "$DISCOVER_ROOT/nested/proj-y/__threads__"

registry_before_discover="$(cat "$REGISTRY")"

run_umbod discover "$DISCOVER_ROOT" --json
discover_flat_preview="$UMBOD_STDOUT"
if ! grep -q '"name": *"proj-x"' <<< "$discover_flat_preview"; then
    echo "    discover (non-recursive preview): $discover_flat_preview" >&2
    record_fail "non-recursive discover must find proj-x (immediate child)"
fi
if grep -q '"name": *"proj-y"' <<< "$discover_flat_preview"; then
    echo "    discover (non-recursive preview): $discover_flat_preview" >&2
    record_fail "non-recursive discover must NOT find proj-y (nested two levels down)"
fi
if [[ "$(cat "$REGISTRY")" != "$registry_before_discover" ]]; then
    record_fail "discover preview (no --confirm) must not touch the registry file"
fi
pass "discover (non-recursive, preview): finds proj-x only, registry untouched"

run_umbod discover "$DISCOVER_ROOT" --recursive --json
discover_recursive_preview="$UMBOD_STDOUT"
if ! grep -q '"name": *"proj-x"' <<< "$discover_recursive_preview" \
    || ! grep -q '"name": *"proj-y"' <<< "$discover_recursive_preview"; then
    echo "    discover (recursive preview): $discover_recursive_preview" >&2
    record_fail "recursive discover must find both proj-x and proj-y"
fi
if [[ "$(cat "$REGISTRY")" != "$registry_before_discover" ]]; then
    record_fail "recursive discover preview (no --confirm) must not touch the registry file"
fi
pass "discover (recursive, preview): finds both proj-x and proj-y, registry untouched"

# --confirm, non-recursive: only proj-x actually registers.
run_umbod discover "$DISCOVER_ROOT" --confirm --json
if ! grep -q "proj-x" "$REGISTRY"; then
    cat "$REGISTRY" >&2
    record_fail "discover --confirm (non-recursive) must register proj-x"
fi
if grep -q "proj-y" "$REGISTRY"; then
    cat "$REGISTRY" >&2
    record_fail "discover --confirm (non-recursive) must NOT register proj-y"
fi
pass "discover --confirm (non-recursive): proj-x registered, proj-y still absent"

# --confirm, recursive: proj-y now registers; proj-x is a same-name
# collision (already registered above) and must be skipped, not
# re-added or errored.
run_umbod discover "$DISCOVER_ROOT" --recursive --confirm --json
discover_recursive_confirm="$UMBOD_STDOUT"
if ! grep -q '"kind": *"skip_collision"' <<< "$discover_recursive_confirm"; then
    echo "    discover --confirm (recursive): $discover_recursive_confirm" >&2
    record_fail "expected proj-x to be reported as a skip_collision (already registered)"
fi
if ! grep -q "proj-y" "$REGISTRY"; then
    cat "$REGISTRY" >&2
    record_fail "discover --confirm (recursive) must register proj-y once proj-x is already taken"
fi
pass "discover --confirm (recursive): proj-y newly registered, proj-x reported as a collision"

# ---------------------------------------------------------------------------
# THE SEAM: after `project foo --add <p> --confirm`, a root-consuming
# command reached via `--project foo` from an UNRELATED cwd operates on
# <p> — never on the cwd, never on any other registered project.
# ---------------------------------------------------------------------------

SEAM_PROJECT_DIR="$SANDBOX_DIR/seam-project"
make_git_repo "$SEAM_PROJECT_DIR"
run_umbod project seamproj --add "$SEAM_PROJECT_DIR" --confirm

UNRELATED_CWD="$SANDBOX_DIR/unrelated-cwd"
mkdir -p "$UNRELATED_CWD"

# `init` from a cwd that has nothing to do with $SEAM_PROJECT_DIR (not
# an ancestor, not a descendant, not even a git repo itself) must still
# scaffold the topic under the REGISTERED path.
cd "$UNRELATED_CWD"
run_umbod --project seamproj init seam-topic
cd "$SANDBOX_DIR"

if [[ ! -f "$SEAM_PROJECT_DIR/__threads__/seam-topic/STATUS.md" ]]; then
    record_fail "SEAM: 'umbod --project seamproj init seam-topic' from an unrelated cwd \
must scaffold under the registered project path, not under \$UNRELATED_CWD"
fi
if [[ -e "$UNRELATED_CWD/__threads__" ]]; then
    record_fail "SEAM: init must never create __threads__ under the unrelated cwd itself"
fi
pass "SEAM: --project seamproj init (from an unrelated cwd) scaffolds under the registered path"

# `status` (a second root-consuming command) from a DIFFERENT unrelated
# cwd must see the topic just scaffolded above, proving --project
# resolution is not somehow anchored to whichever cwd happened to run
# the earlier command.
SECOND_UNRELATED_CWD="$SANDBOX_DIR/second-unrelated-cwd"
mkdir -p "$SECOND_UNRELATED_CWD"
cd "$SECOND_UNRELATED_CWD"
run_umbod --project seamproj status --json
seam_status="$UMBOD_STDOUT"
cd "$SANDBOX_DIR"

if ! grep -q '"topic": *"seam-topic"' <<< "$seam_status"; then
    echo "    status --json: $seam_status" >&2
    record_fail "SEAM: 'umbod --project seamproj status' from a second unrelated cwd \
must see seam-topic (registered path, not either unrelated cwd)"
fi
pass "SEAM: --project seamproj status (from a second unrelated cwd) sees the registered project's own topic"

# ---------------------------------------------------------------------------
# `umbod list` — the top rung of the list -> status -> show zoom ladder,
# read against the very registry this scenario has been populating above
# (alpha, proj-x, proj-y, seamproj are all still registered at this
# point). Appended at the END so the sibling `discover` leaf's own
# additions to this file conflict only additively.
# ---------------------------------------------------------------------------

LIST_UNRELATED_CWD="$SANDBOX_DIR/list-unrelated-cwd"
mkdir -p "$LIST_UNRELATED_CWD"
cd "$LIST_UNRELATED_CWD"
run_umbod list
list_from_outside="$UMBOD_STDOUT"
cd "$SANDBOX_DIR"

if ! grep -q "alpha" <<< "$list_from_outside" || ! grep -q "seamproj" <<< "$list_from_outside"; then
    echo "    list (from an unrelated cwd): $list_from_outside" >&2
    record_fail "expected every registered project (alpha, seamproj, ...) to appear in 'umbod list'"
fi
pass "list (from an unrelated cwd): shows every registered project, exit 0"

run_umbod --project seamproj list
list_via_project_flag="$UMBOD_STDOUT"
if ! grep -q "seamproj.*(here)" <<< "$list_via_project_flag"; then
    echo "    --project seamproj list: $list_via_project_flag" >&2
    record_fail "expected seamproj's row to be marked (here) via --project"
fi
pass "--project seamproj list: marks seamproj's row (here)"

# Delete one fixture root (alpha's) after the fact: `list` must still
# exit 0 and report that row as `missing`, never abort the whole table.
rm -rf "$PROJECT_A_DIR"
run_umbod list
list_after_delete="$UMBOD_STDOUT"
if ! grep -q "alpha.*missing" <<< "$list_after_delete"; then
    echo "    list (after deleting alpha's root): $list_after_delete" >&2
    record_fail "expected alpha's row to read 'missing' after its registered root was deleted"
fi
pass "list (after deleting a fixture root): exit 0, that row reads missing"

# `umbod list --json | jq -e 'length >= 1'` equivalent: this harness's
# other assertions are all plain `grep -q` over JSON substrings (see
# every check above), with no `jq`/`python3` dependency anywhere in
# lib.sh or a sibling scenario, so this follows that established
# convention rather than introducing a new tool dependency for one check.
run_umbod list --json
list_json="$UMBOD_STDOUT"
name_count="$(grep -o '"name":' <<< "$list_json" | wc -l | tr -d ' ')"
if [[ "$name_count" -lt 1 ]]; then
    echo "    list --json: $list_json" >&2
    record_fail "expected 'umbod list --json' to report at least one row (jq -e 'length >= 1' equivalent)"
fi
pass "list --json: reports at least one row (length >= 1)"

# ---------------------------------------------------------------------------
# `discover --recursive -j`: byte-identical stdout across job counts,
# empty stderr at any -j, and `-j 0` rejected with E_ARGUMENT (exit 8)
# ---------------------------------------------------------------------------
#
# tests/cmd_discover.rs already pins jobs-parity against the walkdir
# oracle in-process (discover::tests::parity — 9 fixtures x jobs in
# {1, 2, 4, 8}). What this block adds is the same guarantee across a
# REAL process boundary and a real filesystem tree — this harness's
# whole reason to exist (see the file header) — plus the one
# clap-vs-handler exit-code distinction (`-j 0`) that can only be
# observed by actually spawning the binary and reading its exit
# status, not by calling the library function directly.

JOBS_TREE="$SANDBOX_DIR/jobs-tree"
mkdir -p \
    "$JOBS_TREE/alpha/__threads__" \
    "$JOBS_TREE/nested/beta/__threads__" \
    "$JOBS_TREE/nested/deeper/gamma/__threads__"

run_umbod discover "$JOBS_TREE" --recursive -j 1 --json
stdout_j1="$UMBOD_STDOUT"
stderr_j1="$UMBOD_STDERR"

run_umbod discover "$JOBS_TREE" --recursive -j 4 --json
stdout_j4="$UMBOD_STDOUT"
stderr_j4="$UMBOD_STDERR"

if [[ "$stdout_j1" != "$stdout_j4" ]]; then
    echo "    -j 1 stdout: $stdout_j1" >&2
    echo "    -j 4 stdout: $stdout_j4" >&2
    record_fail "discover --recursive -j 1 and -j 4 must produce byte-identical stdout"
fi
pass "discover --recursive: -j 1 and -j 4 produce byte-identical stdout"

if [[ -n "$stderr_j1" || -n "$stderr_j4" ]]; then
    echo "    -j 1 stderr: $stderr_j1" >&2
    echo "    -j 4 stderr: $stderr_j4" >&2
    record_fail "discover --recursive with piped stderr must write zero progress bytes, at any -j"
fi
pass "discover --recursive: piped (non-TTY) stderr stays empty at -j 1 and -j 4"

run_umbod_expect_fail discover "$JOBS_TREE" --recursive -j 0
if [[ "$UMBOD_EXIT" -ne 8 ]]; then
    echo "    stderr: $UMBOD_STDERR" >&2
    record_fail "discover --recursive -j 0 must exit 8 (E_ARGUMENT — handler-side, not clap's own usage-error exit 2), got $UMBOD_EXIT"
fi
pass "discover --recursive -j 0 exits 8 (E_ARGUMENT)"

summary
