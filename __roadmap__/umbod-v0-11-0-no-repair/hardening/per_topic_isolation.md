# Per Topic Isolation

**Goal**: A broken STATUS.md in one topic no longer breaks commands that target another topic, and `next` lists the broken topic as excluded instead of failing.
**Pre-conditions**:
- [ ] Level 1 merged; task branch cut from the integration tip; baseline green
- [ ] Campaign Gotchas and R03 (what is deliberately NOT in scope: aggregate `invalid` rows) read in full
**Success Gates**:
- ⬜ With `__threads__/beta/STATUS.md` corrupted, these succeed on healthy `alpha`: `begin-cycle`, `finish-cycle`, `abort-cycle`, `ask`, `diff`, `inbox-ack`, `answer`, `inbox`, `show`, `log`
- ⬜ Targeting the broken topic still exits 2 `E_SCHEMA` (`tests/e2e/08_exit_codes.sh` and `cmd_show_malformed_status_is_schema_invalid` unchanged); an unknown slug still exits 4; a slug failing `SLUG_PATTERN` (e.g. `../x`) is rejected without reading outside `__threads__/`
- ⬜ `next` exits 0 with the broken topic listed as excluded, `excluded_reason` naming its STATUS.md (no JSON schema change)
- ⬜ `status`, `questions` and `list` behaviour unchanged (R03 defers them)
- ⬜ `cargo test --no-fail-fast` 0 `test result: FAILED`; clippy no new warning; `regen_docs -- --check` passes
**References**: `src/topics.rs:176` `enumerate_topics` (strict at `:208`), `src/commands/shared/mod.rs:56` `find_topic`, `src/matcher.rs:71,82` `SLUG_PATTERN`/`validate_slug`, `src/commands/pi/next.rs:224,264` (`excluded_reason`); call sites listed in `hardening/README.md` region ownership; R03

## Step 1: Pin isolation
**Goal**: Red tests for the broken-sibling cases.
**Implementation Logic**:
New file `tests/topic_isolation.rs`: scaffold healthy `alpha` and `beta`, corrupt beta's STATUS.md, then exercise each command from Success Gate 1 on alpha through its library handler (or the binary where the handler needs process state), asserting success. Add: targeting beta → `expect_schema_invalid`; `ghost` → `expect_not_found`; `../alpha` → rejected and nothing read outside `__threads__/`; `next` → Ok, beta excluded with a reason containing `STATUS.md`.
**Deliverables**: `tests/topic_isolation.rs` — `isolation_<command>_ignores_broken_sibling` per command, `isolation_broken_target_is_schema_invalid`, `isolation_unknown_slug_is_not_found`, `isolation_rejects_path_traversal_slug`, `isolation_next_excludes_broken_topic`
**Consistency Checks**: `cargo test --test topic_isolation` (expected: FAIL)
**Commit**: `test(topics): pin per-topic isolation from a broken sibling`

## Step 2: Load only the targeted topic
**Goal**: Single-slug commands parse only their own STATUS.md.
**Implementation Logic**:
In `src/topics.rs` add `pub fn load_topic(project_root: &Path, slug: &str) -> TopicsResult<Topic>` (validate the slug against `SLUG_PATTERN` first; missing dir → the same not-found error `find_topic` produces today; parse that topic's STATUS only) and `pub fn enumerate_topics_lenient(project_root) -> TopicsResult<(Vec<Topic>, Vec<BrokenTopic>)>` with `pub struct BrokenTopic { slug, status_path, error: String }`; keep `enumerate_topics` strict as a wrapper (`tests/topics_io.rs:135` pins it). Replace `enumerate_topics` + `find_topic` with `load_topic` at the single-slug call sites (`begin_cycle.rs:145`, `finish_cycle.rs:206`, `abort_cycle.rs:63`, `diff.rs:151`, `inbox_ack.rs:183`, `pi/inbox.rs:84`, `pi/show.rs:437`, `shared/log.rs:232`). For the glob-matching commands (`ask.rs:144`, `answer.rs:150`) match against directory names via `enumerate_topics_lenient`, so a broken non-matching sibling is ignored and a broken match errors naming its file. Keep every error-to-exit mapping identical.
**Deliverables**: `src/topics.rs` — `load_topic`, `enumerate_topics_lenient`, `BrokenTopic`; updated topic resolution in the ten commands above
**Consistency Checks**: `cargo test --test topic_isolation` (expected: FAIL — `next` still pending); `cargo test --test topics_io --test cmd_dashboard` (expected: PASS)
**Commit**: `fix(topics): resolve a single topic without parsing its siblings`

## Step 3: `next` excludes a broken topic
**Goal**: The routine's entry point keeps working when one topic is broken.
**Implementation Logic**:
In `src/commands/pi/next.rs:224` use `enumerate_topics_lenient`; add each `BrokenTopic` as a candidate with `excluded_reason: Some(format!("STATUS.md unreadable ({path}): {error}"))`, never the winner; exit 0. Document the behaviour in docs/cli.md `next` section and regenerate.
**Deliverables**: `src/commands/pi/next.rs` — broken-topic exclusion; `docs/cli.md` `next` section
**Consistency Checks**: `cargo test --test topic_isolation` (expected: PASS); `cargo build --release && cargo run --example regen_docs -- --check` (expected: PASS); `cargo test --no-fail-fast 2>&1 | tee test.log; ! grep -q "test result: FAILED" test.log` (expected: PASS)
**Commit**: `fix(next): list a topic with an unreadable STATUS as excluded`
