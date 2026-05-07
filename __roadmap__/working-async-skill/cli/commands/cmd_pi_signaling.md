# cmd_pi_signaling

**Goal**: Implement PI signaling commands `ack` and `inbox` (append), plus the Shared `questions` cross-topic dashboard. (Per the plan's "Shared" tag, `questions` is intended to be callable by both PI and LLM; the implementation lives under `commands/shared/`, but it is wired through PI dispatch as well.)
**Pre-conditions**:
- [ ] Branch `task/cmd-pi-signaling` from `milestone/working-async-skill`
- [ ] Core modules complete
**Success Gates**:
- ✅ `wkas ack <topic>` writes a marker file recording PI acknowledgement; auto-flip predicate detects it as resolution-shaped signal
- ✅ `wkas inbox <topic> --append "<text>" [--re-cycle N]` appends atomically with optional `re: cycle-N` prefix
- ✅ `wkas questions [--all|--topic X] [--open|--answered]` lists questions with consistent format
- ✅ Tests cover atomic append + auto-flip detection of ack
**References**: [R01 §wkas ack / §inbox / §QUESTIONS.md format](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: `ack`

**Goal**: One-keystroke "looks good, continue" signal.

**Implementation Logic**:
1. `pub fn run_ack(topic, root)`:
   - Refuses if topic is `closed` or `paused` (PI should explicitly resume those).
   - Writes a marker file `__threads__/<topic>/.wkas-ack` with timestamp (or appends a line to it). The auto-flip predicate (`module_state::classify_signal`) recognizes a fresh marker (mtime > last cycle handoff) as a resolution-shaped signal of class `WkasAck`.
   - Prints "✓ ack recorded for <topic>; next wake will resume."
2. Tests in `tests/cmd_ack.rs` confirm the auto-flip path picks up the marker.

**Deliverables**: `src/commands/pi/ack.rs::run_ack`. `tests/cmd_ack.rs`.
**Consistency Checks**: `cargo test --release cmd_ack` (expected: PASS)
**Commit**: `feat(working-async): implement wkas ack as resolution-shaped signal`

---

## Step 2: `inbox --append`

**Goal**: Atomic append-with-flock to INBOX.md.

**Implementation Logic**:
1. `pub fn run_inbox_append(topic, text, re_cycle: Option<u32>, root)`:
   - Build entry: `<timestamp> [optional "re: cycle-NNN[/path]" prefix] <text>` followed by a blank line.
   - Call `topics::append_inbox(topic, entry)` (which acquires flock).
   - Prints confirmation.
2. Tests in `tests/cmd_inbox.rs` covering concurrent appends (two processes), `re_cycle` prefix preservation, and detection by the auto-flip `InboxReCycle` signal class.

**Deliverables**: `src/commands/pi/inbox.rs::run_inbox_append`. `tests/cmd_inbox.rs`.
**Consistency Checks**: `cargo test --release cmd_inbox` (expected: PASS)
**Commit**: `feat(working-async): implement wkas inbox --append with flock`

---

## Step 3: `questions` dashboard

**Goal**: Cross-topic question listing.

**Implementation Logic**:
1. `pub fn run_questions(all, topic_filter, open, answered, root, json)`:
   - Iterate topics (filtered if `--topic`), parse QUESTIONS via `questions::parse_questions`.
   - Filter open/answered per flags (default = open).
   - Render table or JSON: topic | Q-ID | prompt | asked-cycle | answer-snippet (if answered).
2. Tests in `tests/cmd_questions.rs`.

**Deliverables**: `src/commands/pi/questions.rs::run_questions`. `tests/cmd_questions.rs`.
**Consistency Checks**: `cargo test --release cmd_questions` (expected: PASS)
**Commit**: `feat(working-async): add cross-topic questions dashboard`
