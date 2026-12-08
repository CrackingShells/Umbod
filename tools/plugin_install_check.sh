#!/bin/sh
# Install the plugin from a throwaway marketplace and assert it appears.
#
# `claude plugin validate` and `tools/check_plugin.py` both accept shapes that a
# real install rejects, so this is the only check that exercises the path a user
# takes. Everything it creates is removed on exit, including on failure.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
NAME="umbod-scratch-$$"
WORK=$(mktemp -d)
MARKET="$WORK/market"
PLUGIN="$MARKET/umbod"

cleanup() {
    claude plugin uninstall umbod >/dev/null 2>&1 || true
    claude plugin marketplace remove "$NAME" >/dev/null 2>&1 || true
    # Removing a marketplace leaves its fetched copy behind; a check that litters
    # the user's plugin cache is not repeatable.
    rm -rf "$HOME/.claude/plugins/cache/$NAME" "$HOME/.claude/plugins/marketplaces/$NAME"
    rm -rf "$WORK"
}
trap cleanup EXIT INT TERM

command -v claude >/dev/null 2>&1 || {
    echo "plugin_install_check: the claude CLI is not on PATH; install path not exercised" >&2
    exit 1
}

mkdir -p "$PLUGIN" "$MARKET/.claude-plugin"
# The tree as a user receives it: tracked content, no git metadata, no build output.
(cd "$ROOT" && tar -cf - --exclude=.git --exclude=target --exclude=node_modules .) | (cd "$PLUGIN" && tar -xf -)

cat > "$MARKET/.claude-plugin/marketplace.json" <<EOF
{
  "name": "$NAME",
  "description": "Throwaway marketplace for tools/plugin_install_check.sh.",
  "owner": {"name": "umbod check"},
  "plugins": [
    {
      "name": "umbod",
      "source": "./umbod",
      "description": "Scratch copy of the umbod plugin."
    }
  ]
}
EOF

claude plugin marketplace add "$MARKET" >/dev/null
claude plugin install "umbod@$NAME" >/dev/null

if ! claude plugin list 2>/dev/null | grep -q 'umbod'; then
    echo "plugin_install_check: umbod is not listed after install" >&2
    exit 1
fi

echo "plugin_install_check: umbod installs from a scratch marketplace"
