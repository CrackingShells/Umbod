# Ask CRUD: revise/withdraw/priority

**Goal**: Extend `umbod ask` to the shared family grammar with agent-side revise and withdraw, topic-pattern resolution, and `-t`-optional HEAD inference — and fix the two e2e scripts that execute the retired positional grammar (plan D2, D7, D8, D16).
**Pre-conditions**:
- [ ] L1 merged: `grep -q "pub fn apply_mutation" src/questions.rs`, `grep -q "pub fn resolve_topic_pattern" src/matcher.rs`, `grep -q "pub fn topic_slug_from_head" src/git_ops.rs` → PASS.
- [ ] `sed -n '507,516p' skills/umbod/scripts/umbod/src/cli.rs` shows `Ask{ topic, question, hard }` with no `id` field → PASS.
- [ ] `grep -c 'run_umbod ask' skills/umbod/scripts/umbod/tests/e2e/01_pi_lifecycle.sh skills/umbod/scripts/umbod/tests/e2e/05_phantom_dirty_gate.sh` → 2 files match (stale grammar still executed).
**Success Gates**:
- ⬜ [static] `Ask` variant has `-t/--topic` (optional), `-i/--id` gated by `requires`/`conflicts_with`; local `find_topic` deleted (`! grep -q "fn find_topic" src/commands/llm/ask.rs`).
- ⬜ [run] `ask "text"` from a `topic/<slug>` checkout infers the topic and names it in the summary; from `main` with no `-t` it errors demanding `-t`.
- ⬜ [run] `ask <topic> "positional"` (retired grammar) exits 2; `--revise` without `-i` rejected by clap; revise/withdraw refused on a non-open question.
- ⬜ [run] Both e2e scripts updated to `ask -t "$TOPIC" ...` and pass; `--withdraw` records actor `agent`.
**References**: Approved plan §"The whole family shares one grammar", §D16; decisions D2/D7/D8/D16. Current command: `src/commands/llm/ask.rs`; clap: `src/cli.rs:507-516`.

## Step 1: Extend the Ask clap surface and handler
**Goal**: Adopt `-t/-i/[TEXT]` + mode flags, with HEAD inference and pattern topic resolution.
**Implementation Logic**:
Rebuild `Command::Ask` to `{ topic: Option<String> (-t), id: Option<String> (-i), text: Option<String>, hard, revise, withdraw, priority }`. `-i` `requires`-gated by `--revise`/`--withdraw`, rejected in create mode. `--priority hard|soft` valid in create and revise; `--hard` kept as `conflicts_with="priority"` shorthand. In `run_ask`: resolve `-t` via `resolve_topic_pattern`; if `-t` absent, infer via `git_ops::topic_slug_from_head`, erroring clearly when HEAD is not on a topic branch. Create mints via `append_question`; `--revise`/`--withdraw` call `apply_mutation` (`Revise`/`Dismiss{actor:Agent}`) restricted to open questions. Delete the local `find_topic` (`ask.rs:153`). Summary names the resolved slug.
**Deliverables**: `src/cli.rs` (`Ask` rebuilt), `src/commands/llm/ask.rs` (`run_ask` extended, `find_topic` removed), `src/main.rs` (`Ask` arm).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo build --release && ./target/release/umbod ask --help >/dev/null && ! grep -q "fn find_topic" src/commands/llm/ask.rs` (expected: PASS)
**Commit**: `feat(umbod-ask): shared grammar, revise/withdraw, HEAD inference`

## Step 2: Ask CRUD tests
**Goal**: Pin the new modes, the inference boundary, and the arity rules.
**Implementation Logic**:
Add to `tests/cmd_ask.rs`: create with inferred topic on a `topic/<slug>` checkout (asserts resolved slug in summary); create from `main` with no `-t` → clear error; `--revise` text-only / priority-only / both; revise/withdraw refused on non-open; `--withdraw` records `agent` actor; a clap-arity table (`--revise` without `-i`, `-i` in create mode, `ask <topic> "positional"` → exit 2). Confine to CLI-surface correctness; the stall-counter consequence of `--withdraw` is `ripple_integrity`'s.
**Deliverables**: `tests/cmd_ask.rs` (revise/withdraw/inference/arity cases).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && cargo test --test cmd_ask 2>&1 | grep -q "test result: ok"` (expected: PASS)
**Commit**: `test(umbod-ask): revise/withdraw, inference boundary, arity`

## Step 3: Fix the e2e scripts that execute the retired grammar
**Goal**: Update the two scripts that call positional `ask` from `main`, so the branch that breaks the grammar also fixes its call sites (tip stays green at this merge).
**Implementation Logic**:
In `tests/e2e/01_pi_lifecycle.sh` and `tests/e2e/05_phantom_dirty_gate.sh`, change `run_umbod ask "$TOPIC" "..."` to `run_umbod ask -t "$TOPIC" "..."` — explicit `-t` because both invoke `ask` from `main`, where inference deliberately does not fire. No other behaviour change.
**Deliverables**: `tests/e2e/01_pi_lifecycle.sh`, `tests/e2e/05_phantom_dirty_gate.sh` (positional `ask` → `-t`).
**Consistency Checks**: `cd skills/umbod/scripts/umbod && ! grep -Eq 'run_umbod ask "[^-]' tests/e2e/01_pi_lifecycle.sh tests/e2e/05_phantom_dirty_gate.sh && cargo test --test e2e_scenarios 2>&1 | grep -q "test result: ok"` (expected: PASS)
**Commit**: `test(umbod-ask): update e2e scripts to -t topic grammar`
