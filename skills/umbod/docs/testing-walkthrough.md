# umbod — manual testing & validation walkthrough

This document is the canonical reference for manually driving an umbod
validation cycle against a sandbox in this repo. The commands here are the
ground-truth procedure; keep them in sync with any changes to the tool
invocation surface or MCP configuration. Every path below is relative to the
repository root, so the procedure works from any clone.

## Prerequisites

This walkthrough is the contributor path. It runs a checkout build of `umbod`,
not the release from crates.io (`cargo install umbod --locked`), so a change in
the crate is visible in the sandbox. The binary must be built before running any
cycle. See "Rebuild umbod" below.

---

## Put `umbod` on PATH (contributor path)

This puts the checkout build ahead of any registry install, which `umbod doctor`
then reports as `shadowed-by`. Inside a sandbox (run from `tests/test_<N>/`):

```bash
export PATH="$PWD/.claude/skills/umbod/scripts/umbod/target/release:$PATH"
```

Or the canonical form (run from the repository root, works from anywhere):

```bash
export PATH="$PWD/skills/umbod/scripts/umbod/target/release:$PATH"
```

Same binary either way — the sandbox path resolves through the symlink to
the canonical one.

---

## Rebuild `umbod` (contributor path)

```bash
make docs   # builds target/release/umbod, then checks docs/cli.md against it
```

Or, without make:

```bash
cd skills/umbod/scripts/umbod && cargo build --release
```

---

## Analyse a cycle stream

```bash
python3 tests/_tools/analyze_cycle_stream.py \
    tests/test_<N>/__reports__/umbod_skill_e2e/cycle-NNN.stream.jsonl
```

Add `--out <path>` to write the markdown report to a file, or
`--diff <other.jsonl>` for pairwise cycle comparison.

---

## Fire a walkthrough cycle (manual cron stand-in; contributor path)

Restricts the spawned agent's MCP-server exposure to the three paper-search
servers (`arxiv`, claude.ai PubMed, claude.ai bioRxiv) plus the built-in
`WebFetch` / `WebSearch`. Without `--strict-mcp-config` the agent inherits
all 21 servers from the parent's config (~105 tools); with it, the init
event lists only 18 MCP tools. The MCP config file lives at
`tests/_tools/umbod-mcp-config.json` (gitignored via the `tests/` rule);
reproduced here so it can be reconstructed from the repo alone:

```json
{
  "mcpServers": {
    "claude.ai PubMed": {
      "type": "http",
      "url": "https://pubmed.mcp.claude.com/mcp"
    },
    "claude.ai bioRxiv": {
      "type": "http",
      "url": "https://hcls.mcp.claude.com/biorxiv/mcp"
    },
    "arxiv": {
      "command": "uv",
      "args": ["tool", "run", "arxiv-mcp-server", "--storage-path", "<an absolute path of your own>"]
    }
  }
}
```

claude.ai's OAuth resolves through the parent binary's session, so the two
HTTP-URL entries above need no secrets — auth flows through transparently.

```bash
PROJECT_ROOT="$PWD"
SANDBOX="$PROJECT_ROOT/tests/test_<N>"      # bump <N> per attempt
CYCLE_N=<NNN>                                # zero-padded; bump per cycle
MCP_CONFIG="$PROJECT_ROOT/tests/_tools/umbod-mcp-config.json"

cd "$SANDBOX"
export PATH="$SANDBOX/.claude/skills/umbod/scripts/umbod/target/release:$PATH"
git checkout topic/<topic-slug>

claude --print "Run one cycle of the umbod skill against this project." \
  --add-dir "$SANDBOX" \
  --permission-mode auto \
  --strict-mcp-config \
  --mcp-config "$MCP_CONFIG" \
  --allowedTools \
    'Read' 'Edit' 'Write' \
    'Bash(umbod *)' 'Bash(git *)' 'Bash(cargo *)' 'Bash(colgrep *)' \
    'Agent' 'Task' \
    'WebFetch' 'WebSearch' \
    'mcp__arxiv__*' \
    'mcp__claude_ai_PubMed__*' \
    'mcp__claude_ai_bioRxiv__*' \
  --output-format stream-json \
  --verbose \
  --include-partial-messages \
  --no-session-persistence \
  | tee -a "__reports__/umbod_skill_e2e/cycle-${CYCLE_N}.stream.jsonl"
```

The MCP server names in `--allowedTools` are the ones the **spawned** agent
sees (`claude_ai_PubMed`, `claude_ai_bioRxiv`, `arxiv`), not the UUID-named
form the orchestrator sees. The two namespaces differ; the spawned form is
what counts here.
