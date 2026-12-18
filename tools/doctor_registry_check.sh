#!/usr/bin/env bash
# Simulate a registry install end to end and assert what `umbod doctor` says.
#
# The unit tests cover doctor's decisions through pure seams. This is the only
# check that builds the packaged crate the way `cargo install umbod` does and
# runs the installed binary: it proves build.rs classifies a packaged tree as
# `registry` (not `local`, even though a checkout is the nearest git tree) and
# that the exit policy holds in three network conditions.
#
# Needs a clean, committed tree (cargo package records the commit and refuses a
# dirty tree). Everything it creates is removed on exit, including on failure.
# It installs with `--root <scratch>`, never into ~/.cargo/bin.
#
# Usage: bash tools/doctor_registry_check.sh
# Honours CARGO_TARGET_DIR so a shared build cache is reused.
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
CRATE_DIR="$ROOT/skills/umbod/scripts/umbod"
MANIFEST="$CRATE_DIR/Cargo.toml"
SCRATCH=$(mktemp -d)
PACKAGED=""   # the .crate and unpack dir cargo package leaves in the target dir

fail() {
    echo "doctor_registry_check: $*" >&2
    exit 1
}

cleanup() {
    rm -rf "$SCRATCH"
    if [ -n "$PACKAGED" ]; then
        rm -rf "$PACKAGED.crate" "$PACKAGED"
    fi
}
# Signals exit (so the EXIT trap runs the cleanup once, with the usual 128+n status).
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

command -v cargo >/dev/null 2>&1 || fail "cargo is not on PATH"
command -v git >/dev/null 2>&1 || fail "git is not on PATH"
command -v python3 >/dev/null 2>&1 || fail "python3 is not on PATH"

if [ -n "$(git -C "$ROOT" status --porcelain)" ]; then
    fail "the working tree is dirty; commit first (cargo package needs a clean committed tree)"
fi

VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$MANIFEST" | head -n 1)
[ -n "$VERSION" ] || fail "cannot read the version from $MANIFEST"

TARGET=$(cargo metadata --no-deps --format-version 1 --manifest-path "$MANIFEST" \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
PACKAGED="$TARGET/package/umbod-$VERSION"

echo "doctor_registry_check: packaging umbod $VERSION"
cargo package --locked --quiet --manifest-path "$MANIFEST"
[ -f "$PACKAGED.crate" ] || fail "cargo package did not produce $PACKAGED.crate"

mkdir -p "$SCRATCH/src" "$SCRATCH/proj"
tar -xzf "$PACKAGED.crate" -C "$SCRATCH/src"
UNPACKED="$SCRATCH/src/umbod-$VERSION"
[ -f "$UNPACKED/.cargo_vcs_info.json" ] || fail "the packaged crate has no .cargo_vcs_info.json"

echo "doctor_registry_check: installing the packaged crate into a scratch root"
cargo install --locked --quiet --path "$UNPACKED" --root "$SCRATCH/root"
BIN="$SCRATCH/root/bin/umbod"
[ -x "$BIN" ] || fail "the scratch install produced no $BIN"

# The binary runs from a fresh git repository, as a user's project would be.
git -C "$SCRATCH/proj" init -q

# assert_json <file> <allowed update statuses, space separated>
# Checks the doctor JSON: a registry install, staleness not_applicable, and an
# update status among the allowed ones.
assert_json() {
    python3 - "$1" "$2" <<'PY' || return 1
import json, sys
path, allowed = sys.argv[1], sys.argv[2].split()
with open(path) as fh:
    doc = json.load(fh)
problems = []
if doc["install"]["source"] != "registry":
    problems.append("install.source is %r, want 'registry'" % doc["install"]["source"])
if doc["staleness"] != "not_applicable":
    problems.append("staleness is %r, want 'not_applicable'" % doc["staleness"])
if doc["update"]["status"] not in allowed:
    problems.append("update.status is %r, want one of %s" % (doc["update"]["status"], allowed))
if problems:
    sys.exit("; ".join(problems))
print("  install.source=%s staleness=%s update.status=%s"
      % (doc["install"]["source"], doc["staleness"], doc["update"]["status"]))
PY
}

# run_mode <label> <allowed update statuses> <command prefix and args...>
# Runs doctor in the scratch project, requires exit 0 and a matching report.
run_mode() {
    local label=$1 allowed=$2
    shift 2
    local out="$SCRATCH/out-$label.json" err="$SCRATCH/err-$label.txt" rc=0
    echo "doctor_registry_check: mode '$label' (expect update $allowed)"
    (cd "$SCRATCH/proj" && "$@") >"$out" 2>"$err" || rc=$?
    [ "$rc" -eq 0 ] || fail "mode '$label' exited $rc, want 0: $(cat "$err")"
    assert_json "$out" "$allowed" || fail "mode '$label' reported the wrong thing"
}

# Default: the network is available. Before the first publish the crate is not
# on the index, so `unreachable` (a 404) is expected; afterwards `current`, or
# `available` once a release newer than this checkout exists. All three exit 0.
run_mode default "unreachable current available" \
    env -u UMBOD_OFFLINE "$BIN" doctor -F json

# Network denied at the sandbox: the lookup cannot connect.
DENY='(version 1)(allow default)(deny network*)'
if command -v sandbox-exec >/dev/null 2>&1 \
    && sandbox-exec -p '(version 1)(allow default)' true >/dev/null 2>&1; then
    run_mode network-denied "unreachable" \
        env -u UMBOD_OFFLINE sandbox-exec -p "$DENY" "$BIN" doctor -F json
else
    echo "doctor_registry_check: SKIPPED network-denied mode: sandbox-exec is macOS-only and unusable on $(uname -s) here" >&2
fi

# --offline: no lookup at all.
run_mode offline "skipped" \
    env -u UMBOD_OFFLINE "$BIN" doctor -F json --offline

echo "doctor_registry_check: a packaged-and-installed umbod is classified registry and exits 0"
