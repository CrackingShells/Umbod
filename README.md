# async_work_style

Walkthrough project for the `umbod` skill V0 validation. Sandboxes
under `tests/test_<N>/` each carry a symlinked copy of the live skill
(`tests/test_<N>/.claude/skills/umbod → skills/umbod`), so
any rebuild under `skills/umbod/scripts/umbod/` is visible inside
every sandbox immediately.

## Common commands

### Put `umbod` on PATH

Inside a sandbox (run from `tests/test_<N>/`):

```bash
export PATH="$PWD/.claude/skills/umbod/scripts/umbod/target/release:$PATH"
```

Or the canonical form (works from anywhere, including outside any sandbox):

```bash
export PATH="/Users/hacker/Documents/explore/async_work_style/skills/umbod/scripts/umbod/target/release:$PATH"
```

Same binary either way — the sandbox path resolves through the symlink to
the canonical one.

### Rebuild `umbod`

```bash
cd /Users/hacker/Documents/explore/async_work_style/skills/umbod/scripts/umbod
cargo build --release
```

### Analyse a cycle stream

```bash
python3 /Users/hacker/Documents/explore/async_work_style/tests/_tools/analyze_cycle_stream.py \
    tests/test_<N>/__reports__/umbod_skill_e2e/cycle-NNN.stream.jsonl
```

Add `--out <path>` to write the markdown report to a file, or
`--diff <other.jsonl>` for pairwise cycle comparison.

### Fire a walkthrough cycle (manual cron stand-in)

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
      "args": ["tool", "run", "arxiv-mcp-server", "--storage-path", "/Users/hacker/Documents/papers/arxiv-mcp-server"]
    }
  }
}
```

claude.ai's OAuth resolves through the parent binary's session, so the two
HTTP-URL entries above need no secrets — auth flows through transparently.

```bash
PROJECT_ROOT=/Users/hacker/Documents/explore/async_work_style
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

---

## About the name

*umbod* is the Old Norse word *umboð* — a **mandate or commission to act on
someone's behalf** (*um-* "about, concerning" + *boð* "bidding, commission"). It
lives on in modern Icelandic, where *umboð* is the legal term for the authority
(power of attorney) to act for someone else, and the holder of that mandate is an
*umboðsmaður* — an *umbodsman*. That is exactly what this framework instruments:
an agent advancing an *absent* principal's intent — in good faith, within bounds,
and accountably — across time.

**Pronunciation:** "UM-bod" — /ˈʌm.bɒd/ — two syllables, stress on the first:
*um* as in "umbrella", *bod* as in the slang for "body". The agent role is an
*umbodsman* ("UM-bods-man").
