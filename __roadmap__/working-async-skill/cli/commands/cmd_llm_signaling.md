# cmd_llm_signaling

**Goal**: Implement LLM-facing signaling commands: `ask` (append to QUESTIONS.md), `inbox-ack` (acknowledge + clear INBOX entries).
**Pre-conditions**:
- [ ] Branch `task/cmd-llm-signaling` from `milestone/working-async-skill`
- [ ] Core modules complete
**Success Gates**:
- ✅ `wkas ask <topic> "<question>"` atomically appends a Q-NNN entry; works mid-cycle and on hard-block exit
- ✅ `wkas inbox-ack <topic> --items i1,i2,...` records acknowledgement, archives consumed content, atomically clears INBOX
- ✅ Tests cover Q-ID auto-increment, atomic clear-with-archive
**References**: [R01 §wkas ask / §inbox-ack](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: `ask`

**Goal**: Atomic question append.

**Implementation Logic**:
1. `pub fn run_ask(topic, question_text, root, json)`:
   - Determine current cycle (if mid-cycle): from `cycles::latest_cycle` (use it as `asked: cycle-N` field). If pre-cycle/no cycles yet, omit `asked:` line.
   - Call `questions::append_question(path, question_text, asked_cycle)` → returns the new Q-NNN.
   - Print `{ "q_id": "Q-NNN", "topic": "..." }`.
2. Tests in `tests/cmd_ask.rs`: ID auto-increment across appends, format conformance to the Q-NNN schema.

**Deliverables**: `src/commands/llm/ask.rs::run_ask`. `tests/cmd_ask.rs`.
**Consistency Checks**: `cargo test --release cmd_ask` (expected: PASS)
**Commit**: `feat(working-async): implement wkas ask with auto-incremented Q-IDs`

---

## Step 2: `inbox-ack`

**Goal**: Two-phase consumption of INBOX entries.

**Implementation Logic**:
1. `pub fn run_inbox_ack(topic, items: Vec<String>, root, json)`:
   - `items` is the list of INBOX entry identifiers (e.g., timestamp-based or hash-based — pick one stable scheme: hash of entry text).
   - Read INBOX entries via `topics::read_inbox`, parse into entries (split on blank lines).
   - Verify each `items[i]` matches an entry's hash; refuse if any mismatch (LLM didn't actually file the items).
   - Archive content: write `cycles/cycle-NNN/INBOX-consumed.md` with the listed entries (preserves audit trail).
   - Atomically clear matching entries from INBOX.md (write filtered content via temp+rename, with flock).
   - Print summary.
2. Tests in `tests/cmd_inbox_ack.rs` covering: happy path, mismatch refusal, concurrent INBOX append during ack (the ack must not lose newly-appended entries — only clear the ones it acked).

**Deliverables**: `src/commands/llm/inbox_ack.rs::run_inbox_ack`. `tests/cmd_inbox_ack.rs`.
**Consistency Checks**: `cargo test --release cmd_inbox_ack` (expected: PASS)
**Commit**: `feat(working-async): implement two-phase inbox-ack with archive trail`
