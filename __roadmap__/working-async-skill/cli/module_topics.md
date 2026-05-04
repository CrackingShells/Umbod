# module_topics

**Goal**: Topic enumeration, INTENT/INBOX/QUESTIONS file I/O, ranking for `wake`, and the standardized QUESTIONS.md parser.
**Pre-conditions**:
- [ ] Branch `task/module-topics` from `milestone/working-async-skill`
- [ ] `cargo_scaffold` complete
**Success Gates**:
- ✅ `enumerate_topics(project_root)` returns all `__threads__/*/` directories with parsed STATUS metadata
- ✅ QUESTIONS.md parser detects open vs answered questions deterministically (per the design's `## Q-NNN` schema)
- ✅ INBOX append/clear is atomic and concurrent-write-safe (flock)
- ✅ Ranking function (`select_next_topic`) implements priority + oldest-cycle tiebreak from the design
- ✅ Unit tests cover edge cases (empty dirs, missing files, malformed Q-IDs, concurrent appends)
**References**: [R01 §Topic selection / §QUESTIONS.md format / §INBOX semantics](../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Topic enumeration and INTENT/INBOX I/O

**Goal**: Walk `__threads__/*/`, return parsed topic descriptors.

**Implementation Logic**:
1. `pub struct Topic { slug, status, intent_path, inbox_path, questions_path, status_path, cycles_dir, root }`.
2. `pub fn enumerate_topics(project_root: &Path) -> Result<Vec<Topic>>` uses `walkdir` to scan `__threads__/*/` (depth 1 only), reads each STATUS.md via `state::parse_status`, builds Topic records. Skips `__threads__/_errands/` if marked specially? Actually per design `_errands` is just a topic. Include it.
3. `pub fn read_intent(topic: &Topic) -> Result<String>` and `pub fn read_inbox(topic: &Topic) -> Result<String>`. Plain text reads.
4. `pub fn append_inbox(topic: &Topic, entry: &str) -> Result<()>` acquires `flock` on INBOX.md, appends with timestamp, releases lock. Uses `fs2` crate for flock.
5. `pub fn clear_inbox(topic: &Topic, archived_to: Option<&Path>) -> Result<String>` reads INBOX, optionally archives content to a path under cycle dir, atomically truncates.
6. Tests in `tests/topics_io.rs`.

**Deliverables**: `src/topics.rs` with `Topic`, `enumerate_topics`, `read_intent`, `read_inbox`, `append_inbox`, `clear_inbox`. `tests/topics_io.rs`.
**Consistency Checks**: `cargo test --release topics_io` (expected: PASS)
**Commit**: `feat(working-async): implement topic enumeration and INTENT/INBOX I/O`

---

## Step 2: QUESTIONS.md parser

**Goal**: Parse the standardized QUESTIONS.md format; classify open vs answered.

**Implementation Logic**:
1. `pub struct Question { id: String, asked_cycle: Option<u32>, prompt: String, answer: Option<String> }`.
2. `pub fn parse_questions(path: &Path) -> Result<Vec<Question>>` parses H2 sections matching `^## (Q-\d{3,}) (.+)$`, then captures the `*asked: cycle-N*` line and the `*answer:* …` block.
3. A question is **open** iff `answer.is_none() || answer.as_ref().map_or(true, |s| s.trim().is_empty())`.
4. `pub fn count_open(topic: &Topic) -> Result<usize>` and `pub fn next_q_id(path: &Path) -> Result<String>` (auto-incrementing Q-NNN).
5. `pub fn append_question(path: &Path, prompt: &str, asked_cycle: Option<u32>) -> Result<String>` (returns the new Q-ID).
6. Strict on format: malformed sections (missing Q-ID, duplicate IDs, missing `*answer:*` line) return `Err`. The `validate` module surfaces these as user-facing warnings.
7. Tests in `tests/questions_parser.rs` — open/answered classification, Q-ID auto-increment, malformed-section error paths.

**Deliverables**: `src/questions.rs` (split from topics for clarity) with `Question`, `parse_questions`, `count_open`, `next_q_id`, `append_question`. `tests/questions_parser.rs`.
**Consistency Checks**: `cargo test --release questions_parser` (expected: PASS)
**Commit**: `feat(working-async): add QUESTIONS.md parser with open/answered classification`

---

## Step 3: Topic selection ranking

**Goal**: Implement the `wake` selection algorithm.

**Implementation Logic**:
1. `pub fn select_next_topic(topics: Vec<Topic>) -> Option<Topic>`:
   - Filter to `state == Active` (after auto-flips have been applied externally — this fn is pure ranking).
   - Sort by: priority (High > Normal > Low), then `last_cycle_at` ascending (oldest first), then first-cycle topics (no `cycles/` dir) get a bump within their tier.
   - Return first.
2. `last_cycle_at` is computed live from filesystem: max mtime of `cycles/cycle-N/HANDOFF.md` (per design's no-cached-fields policy). Implementation: `cycles::last_cycle_mtime(topic) -> Option<SystemTime>` (lives in `module_cycles`; use forward-declared trait if needed for testability).
3. Tests in `tests/topic_selection.rs` — priority order, tiebreak, first-cycle bump, all-empty case.

**Deliverables**: `src/topics.rs::select_next_topic`. `tests/topic_selection.rs`.
**Consistency Checks**: `cargo test --release topic_selection` (expected: PASS)
**Commit**: `feat(working-async): implement wake-time topic selection ranking`
