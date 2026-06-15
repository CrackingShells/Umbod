# Human / LLM / markdown renderers

**Goal**: Implement the three renderers that turn a `Document` (from `ux::render::doc`) into human ANSI, LLM-terse, and embedded-markdown output, exactly per the canon — additive only, no command wired yet.
**Pre-conditions**:
- [ ] `architecture` node done (Document model, `ux::color` tiers, `JsonRenderer` exist).
- [ ] R02 canon round-0 read (`__canons__/wkas-output-ux/00-tokens_v0.md`, `00-guidelines_v0.md`).
**Success Gates**:
- ⬜ `cargo test` + `cargo clippy -- -D warnings` pass; no existing command output changes (no command calls these yet).
- ⬜ `HumanRenderer` renders every `Block` variant per canon: bold `t.h1`/`t.h2` headings, dim KV labels, padded tables with one hue state column, coloured-word callouts, `▏` gutter from a doc/section accent, dim `(none)` empties, `→` only.
- ⬜ `LlmRenderer` renders the same `Document` as terse, uncoloured, flat `key: value` + stable section labels — no padding/gutter/colour.
- ⬜ Honors `ColorConfig` (no escapes when disabled / piped); never emits a retired glyph (`✓ ✗ ⚠ ⏸ 🔒`).
**References**: [R02 guidelines](../../../__canons__/wkas-output-ux/00-guidelines_v0.md) — Ch.3 typography, Ch.4 gutter/markers, Ch.5 composition. [R02 tokens](../../../__canons__/wkas-output-ux/00-tokens_v0.md) — colour roles, emphasis, layout, marker set. Color helpers in `src/ux/color.rs` (`paint_state`, `paint_tier`, `paint_path`); padding precedent in `src/commands/pi/status.rs::display_padded`.

## Step 1: Minimal markdown→ANSI renderer
**Goal**: Render embedded HANDOFF/WORKLOG/INTENT markdown bodies legibly without a heavy dependency.
**Implementation Logic**:
Add `src/ux/render/markdown.rs` with `fn render_markdown(src: &str, color: &ColorConfig) -> String` handling a deliberately small CommonMark subset: ATX headings (`#`..`###` → bold, dim leading `#` stripped), unordered list items (`- `/`* ` → `l.indent` + bullet), bold `**x**` (→ bold), inline code `` `x` `` (→ dim), and fenced code blocks (```` ``` ```` → each line dim, fence lines dropped). Everything else passes through verbatim. When `color` is disabled, return the text with only structural normalisation (no escapes). WHY: `show`/`log` embed author-written markdown; minimal styling makes it scannable while honoring the fewer-deps preference (`termimad` is a noted fallback, not used here).
**Deliverables**: `src/ux/render/markdown.rs` (`render_markdown`); `render/mod.rs` re-export; unit tests covering headings, bullets, bold, inline code, fenced block, and the colour-disabled path (asserts no `\x1b`).
**Consistency Checks**: `cargo test -p wkas render::markdown` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add minimal markdown-to-ANSI renderer`

## Step 2: HumanRenderer
**Goal**: Render a `Document` to canon-compliant human ANSI.
**Implementation Logic**:
Add `src/ux/render/human.rs` with `struct HumanRenderer<'a> { color: &'a ColorConfig }` and `fn render(&self, doc: &Document) -> String`. Map blocks per canon: `Document.title` → `t.h1` (bold + accent); `Heading` → `t.h2` (bold, Title case as authored); `Section` → heading + indented child blocks; `Paragraph` → verbatim; `KeyValues` → `l.indent` rows with dim label + `Field`-typed value (state via `paint_state`, severity/tier via `paint_tier`, path via `paint_path`, id/meta dim, count/plain default); `Table` → header row in dim, columns left-padded to longest cell + `l.col-gap` (pad the PLAIN text then wrap in colour — mirror `status.rs::display_padded`), exactly one state column hued; `List` → `l.indent` + `-`; `Callout` → severity-coloured WORD prefix (no glyph); `Diff` → `+` lines green, `-` lines red; `Markdown` → `render_markdown`; `Empty` → dim `(none)` (or the provided placeholder). Support a left **gutter**: if the `Document`/`Section` carries an accent (a state or severity), prefix every emitted line with `m.gutter` `▏` painted in that accent's colour + `l.gutter-pad`. To carry the accent, extend `doc.rs` minimally (e.g. `Document { accent: Option<Field> }`) — additive, keep existing tests compiling. Route all colour through `ux::color` painters; never hardcode SGR codes outside `ux::color`. WHY: this is the canon made executable; one renderer means every command inherits identical styling.
**Deliverables**: `src/ux/render/human.rs` (`HumanRenderer`, `render`); any minimal `doc.rs` accent field; `render/mod.rs` re-export; unit tests per block variant incl. a gutter test (asserts `▏` + state colour) and a colour-disabled test (no `\x1b`, plain layout intact).
**Consistency Checks**: `cargo test -p wkas render::human` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add HumanRenderer for the Document model`

## Step 3: LlmRenderer
**Goal**: Render the same `Document` as terse, deterministic, token-efficient text for agent consumption.
**Implementation Logic**:
Add `src/ux/render/llm.rs` with `struct LlmRenderer` and `fn render(&self, doc: &Document) -> String`. Always uncoloured. Layout: stable section labels followed by flat `key: value` lines; `KeyValues` → `label: value` (one per line); `Table` → one line per row as `col_header=value` pairs joined by `; ` (stable, parser-friendly), no padding; `List` → `- item`; `Callout` → `severity: text`; `Diff` → `+`/`-` prefixed lines; `Markdown`/`Paragraph` → verbatim trimmed; `Empty` → `(none)`; gutter/accent ignored (no decoration). WHY: the LLM face is a render of the SAME model so it cannot drift from human/JSON; terseness saves tokens and the stable shape is parseable.
**Deliverables**: `src/ux/render/llm.rs` (`LlmRenderer`, `render`); `render/mod.rs` re-export; unit tests asserting flat key:value output, no `\x1b`, no padding runs, deterministic ordering.
**Consistency Checks**: `cargo test -p wkas render::llm` (expected: PASS)
**Commit**: `feat(wkas-output-ux): add LlmRenderer for the Document model`

## Step 4: Cross-renderer golden test + lint pass
**Goal**: Lock the three faces against one representative `Document` and leave the tree clean.
**Implementation Logic**:
Add a test that builds one representative `Document` (title + Section with KeyValues incl. a `State`, a Table with a state column, a List, a Callout, an Empty) and snapshots all three renders: HumanRenderer (colour forced on via a `ColorConfig` test ctor) shows the gutter + hues + padded table; LlmRenderer shows flat key:value with no escapes. Assert the human render contains `▏` and a state SGR, the llm render contains neither, and neither contains a retired glyph. Resolve any clippy warnings (suppress pre-emptive re-export warnings with a noted `#[allow(unused_imports)]` only if still unconsumed). WHY: a single golden across faces is the cheapest guard that they stay consistent renders of one model.
**Deliverables**: a cross-renderer golden test naming the representative `Document`; clean `cargo clippy -- -D warnings`.
**Consistency Checks**: `cargo test -p wkas` (expected: PASS)
**Commit**: `test(wkas-output-ux): golden-test the three renderers against one Document`
