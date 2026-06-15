# show command

**Goal**: Refactor `wkas show` onto the single-source-of-truth pattern — one `ShowView` feeding JSON (unchanged schema), `HumanRenderer`, and `LlmRenderer` — establishing the template the other sweep leaves follow.
**Pre-conditions**:
- [ ] `architecture` + `renderers` nodes done (`Document`, `HumanRenderer`, `LlmRenderer`, `JsonRenderer`, `ux::color` painters exist; handlers already receive `OutputMode`+`ColorConfig`).
- [ ] R02 canon read (`__canons__/wkas-output-ux/`).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass.
- ⬜ `wkas show --json` byte-stable: the existing `tests/cmd_show.rs` JSON contract (incl. 64-char inbox `id`) passes unchanged.
- ⬜ Human output is canon-styled (state gutter, bold sections, dim KV labels, rendered markdown bodies, list of open questions w/ `[soft]`, inbox short ids, recent commits) and emits no retired glyph.
- ⬜ `wkas show --format llm` produces terse flat output via `LlmRenderer`.
- ⬜ The old hand-built human `buf` string and the old `json!{}` construction are gone; all three faces derive from `ShowView`.
**References**: [R01 §Target architecture](../../../__reports__/wkas_ux/04-output_ux_architecture_v0.md) — ViewModel→3 renderers. Canon [tokens](../../../__canons__/wkas-output-ux/00-tokens_v0.md) + [guidelines](../../../__canons__/wkas-output-ux/00-guidelines_v0.md). Current handler: `src/commands/pi/show.rs`. JSON contract: `tests/cmd_show.rs`.

## Step 1: Introduce ShowView and serialise JSON from it
**Goal**: Make a typed `ShowView` the single data model; keep the `--json` schema byte-identical.
**Implementation Logic**:
In `src/commands/pi/show.rs` define `struct ShowView` with `#[derive(Serialize)]` whose fields + `#[serde(rename/with)]` reproduce EXACTLY the current `json!` payload keys: `topic`, `frontmatter` (nested object: topic/state/priority/review_cadence/stall_threshold/escalation_reason/proposed_resolution), `intent`, `latest_cycle`, `handoff`, `worklog`, `open_questions`, `questions[]` (id/prompt/asked_cycle/priority/answer/is_open), `recent_commits[]` (oid/summary), `inbox[]` (the existing `InboxEntryView` with the 64-char `id`). Gather the same data the handler gathers today into `ShowView`, then for the JSON branch emit `serde_json::to_string_pretty(&view)`. Do NOT change any key, order that a test checks, or value. WHY: `ShowView` becomes the one source; JSON must stay a faithful serde of it so `cmd_show.rs` stays green.
**Deliverables**: `src/commands/pi/show.rs` — `struct ShowView` (+ nested `Serialize` helpers as needed) replacing the inline `json!` for the JSON branch.
**Consistency Checks**: `cargo test -p wkas --test cmd_show` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): model wkas show as a ShowView serialised to JSON`

## Step 2: ShowView::to_document()
**Goal**: Derive the presentation `Document` (for human + llm) from `ShowView`.
**Implementation Logic**:
Add `fn to_document(&self) -> Document` on `ShowView`: title = topic with `accent = Some(Field::State(state))` (drives the left gutter); a `Section "Status"` with `KeyValues` (state→`Field::State`, priority→`Field::Priority`, review_cadence, stall as count/plain, escalation_reason, proposed_resolution); `Section "Intent"` with `Block::Markdown(intent)`; `Section "Latest cycle: cycle-NNN"` with `Block::Markdown(handoff)` + `Block::Markdown(worklog)` (or `Empty("(none)")` when absent); `Section "Open questions (N)"` as a `List` of `"Q-00X  prompt"` with a trailing ` [soft]` for soft ones, or `Empty` when zero; `Section "Inbox (N)"` as a `List` of `"<short-id>  <preview>"` using the existing `short_entry_id`, or `Empty`; `Section "Recent commits"` as a `List` of `"<short-oid>  <summary>"` or `Empty`. WHY: one `to_document` is the bridge from data to both human and llm faces; the inbox short id keeps the agent-grep affordance in human mode while the 64-char id stays in JSON.
**Deliverables**: `src/commands/pi/show.rs` — `ShowView::to_document(&self) -> Document`; unit test constructing a `ShowView` and asserting the Document has the expected sections/accent.
**Consistency Checks**: `cargo test -p wkas show` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add ShowView::to_document for human/llm rendering`

## Step 3: Render human + llm from the Document; delete the old string builder
**Goal**: Route human and llm output through the shared renderers; remove the bespoke `buf`.
**Implementation Logic**:
In the handler, branch on `OutputMode`: `Json` → step-1 serde; `Human` → `HumanRenderer{color}.render(&view.to_document())`; `Llm` → `LlmRenderer.render(&view.to_document())`. Delete the old hand-built `buf` human string entirely. Update `tests/cmd_show.rs` human assertions to the canon: keep an assertion that the inbox short id is present (the agent-grep contract — accept the canon's `<7hex>` form), assert section headings appear, assert NO retired glyph. Add an assertion (or new test) that `--format llm` output is uncoloured and contains the topic + an open question. WHY: human/llm now derive from the model; tests pin the new canon output.
**Deliverables**: `src/commands/pi/show.rs` handler body (3-way `OutputMode` branch, old `buf` removed); `tests/cmd_show.rs` updated human assertions + an llm-mode assertion. JSON test untouched.
**Consistency Checks**: `cargo test -p wkas --test cmd_show` (expected: PASS)
**Commit**: `refactor(wkas-output-ux): render wkas show human/llm via shared renderers`

## Step 4: Lint + dead-code sweep
**Goal**: Leave the file and tree clean.
**Implementation Logic**:
Remove any now-unused helpers in `show.rs` (e.g. the old `human_frontmatter`/`buf` assembly if fully superseded), keeping `frontmatter`/`question` JSON helpers only if still used by `ShowView`. Run clippy and resolve warnings. Confirm the full suite is green (no other command regressed). WHY: the sweep must not leave dead code or warnings behind.
**Deliverables**: cleaned `src/commands/pi/show.rs`; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `chore(wkas-output-ux): drop dead show-renderer code; lint clean`
