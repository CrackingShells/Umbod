# async_work_style

Walkthrough project for the `working-async` skill V0 validation. Sandboxes
under `tests/test_<N>/` each carry a symlinked copy of the live skill
(`tests/test_<N>/.claude/skills/working-async → skills/working-async`), so
any rebuild under `skills/working-async/scripts/wkas/` is visible inside
every sandbox immediately.

## Common commands

### Put `wkas` on PATH

Inside a sandbox (run from `tests/test_<N>/`):

```bash
export PATH="$PWD/.claude/skills/working-async/scripts/wkas/target/release:$PATH"
```

Or the canonical form (works from anywhere, including outside any sandbox):

```bash
export PATH="/Users/hacker/Documents/explore/async_work_style/skills/working-async/scripts/wkas/target/release:$PATH"
```

Same binary either way — the sandbox path resolves through the symlink to
the canonical one.

### Rebuild `wkas`

```bash
cd /Users/hacker/Documents/explore/async_work_style/skills/working-async/scripts/wkas
cargo build --release
```

### Analyse a cycle stream

```bash
python3 /Users/hacker/Documents/explore/async_work_style/tests/_tools/analyze_cycle_stream.py \
    tests/test_<N>/__reports__/working_async_skill_e2e/cycle-NNN.stream.jsonl
```

Add `--out <path>` to write the markdown report to a file, or
`--diff <other.jsonl>` for pairwise cycle comparison.
