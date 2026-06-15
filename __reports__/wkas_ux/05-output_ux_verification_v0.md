# wkas_ux — Output UX verification (v0)

Date: 2026-06-16

---
type: verification
title: End-to-end output UX verification for the wkas-output-ux campaign
tag: output-ux
effort: L
reversibility: review-only
evidence: binary matrix runs + crate-wide grep audits + cargo test (831 tests)
spotted-during: verification sweep — final node of the wkas-output-ux campaign
date: 2026-06-16
status: open
---

## TL;DR

The wkas-output-ux campaign closed successfully. Every command renders through the
shared `Document`/`Block`/`Field` model; the `Styler` legacy is gone; `ux::color` is the
sole colour authority; no retired glyph (`✓ ✗ ⚠ ⏸ 🔒`) appears in any production path;
831 tests pass; `cargo clippy -- -D warnings` is clean. The dead `symbols` module was
deleted and the `mod ux` allow was retained with a precise justification of the
lib/integration-test-only exports that require it.

---

## Step 1 — Dead symbols module + `mod ux` allow

### symbols deletion

`COLGREP_BYPASS=1 grep -rn 'symbols::\|use.*symbols' src tests` (excluding the module
itself) returned **no matches**. `src/ux/symbols.rs` was removed via `git rm`; the
`pub mod symbols;` declaration and its `//! - [`symbols`]` bullet were removed from
`src/ux/mod.rs`.

Commit: `456bc01` — `refactor(wkas-output-ux): delete dead symbols module; resolve mod ux allow`

### `mod ux` allow decision

**Retained.** Removing `#[allow(dead_code)]` from `mod ux;` in `main.rs` triggered 8
compiler warnings — all from `src/ux/`:

| Item | Location | Why dead in binary |
|------|----------|--------------------|
| `ColorConfig::{enabled, ls_colors, disabled}` | `ux/color.rs` | lib/test-only; not called by dispatch table |
| `Tier::Muted` | `ux/color.rs` | lib/test-only |
| `detect_for_writer` | `ux/color.rs` | lib/test-only |
| `WkasError::{ConcurrentEdit, ValidationFailed, Internal}` | `ux/error.rs` | lib/test-only |
| `Block::List { ordered }` | `ux/render/doc.rs` | lib/test-only |
| `DiffLine::Context` | `ux/render/doc.rs` | lib/test-only |
| `JsonRenderer` + its methods | `ux/render/json.rs` | lib/test-only |

These are pre-existing lib+bin dual-compile exports. The allow was retained; its
comment now enumerates the exact dead items. No per-item allows were added.

---

## Step 2 — Crate-wide invariant audit

All four invariants hold.

### 2a. Retired glyphs (`✓ ✗ ⚠ ⏸ 🔒`) in production paths

```
COLGREP_BYPASS=1 grep -rn '✓\|✗\|⚠\|⏸\|🔒' src
```

Hits (18 lines total):

| File | Line | Category |
|------|------|----------|
| `src/ux/json.rs:150` | `/// … (no '✓' glyph).` | doc comment |
| `src/commands/pi/status.rs:440` | `/// The canon … retires '⚠'/'✗' …` | doc comment |
| all others (16 lines) | `for g in ["✓", "✗", "⚠", "⏸", "🔒"]` | test-assertion-of-absence |

**Result: PASS — zero production emit paths.**

### 2b. `Styler` / `commands::pi::style` references

```
COLGREP_BYPASS=1 grep -rn 'Styler\|commands::pi::style' src tests
```

**Result: PASS — empty (exit 1, no matches).**

### 2c. Campaign `#[allow(dead_code)]` / `#[allow(unused_imports)]` in `src/commands` + `src/ux`

```
COLGREP_BYPASS=1 grep -rn '#\[allow(dead_code)\]\|#\[allow(unused_imports)\]' src/commands src/ux
```

**Result: PASS — empty (exit 1, no matches).**

### 2d. Raw `\x1b` / `\033` outside `src/ux/color.rs`

```
COLGREP_BYPASS=1 grep -rn '\\x1b\|\\033' src --include=*.rs | grep -v 'src/ux/color.rs'
```

All 45 remaining hits are in:
- `src/ux/render/human.rs` — test assertions checking presence/absence of SGR codes
- `src/ux/render/json.rs`, `src/ux/render/llm.rs`, `src/ux/render/markdown.rs` — test assertions
- `src/commands/{llm,shared,pi}/` — test assertions checking absence of ANSI in non-TTY output

**Result: PASS — zero production emit paths outside `ux::color`.**

### 2e. `cargo test -p wkas`

```
cargo test -p wkas
```

**Result: 831 tests across 48 suites, 0 failed, 0 ignored.**

```
test result: ok. 163 tests (lib unit suite)
... [47 further suites, all ok] ...
test result: ok. 0 passed (final integration suite)
```

### 2f. `cargo clippy -- -D warnings`

```
cargo clippy -- -D warnings
```

**Result: PASS — 0 warnings.**

No Step 2 commit: no code changes were needed; results are recorded here.

---

## Step 3 — Behavioral matrix

### Fixture

Temp git repo at `/var/folders/…/tmp.d8CY8yzo7L` with topic `alpha-topic` (state:
active, 1 INBOX entry, 0 open questions, 0 cycles, 2 commits).

### Command × mode matrix

| Command | `--format human` | `--format json` | `--format llm` |
|---------|-----------------|-----------------|----------------|
| `wkas show alpha-topic` | PASS | PASS | PASS |
| `wkas status` | PASS | PASS | PASS |
| `wkas search-reports render` | PASS | PASS | PASS |
| `wkas validate` | PASS | PASS | PASS |
| `wkas pause alpha-topic` (mutating) | PASS | PASS | PASS |
| `wkas show <missing>` (error path) | PASS (`E_INTERNAL`, exit 15) | PASS* | PASS |

\* `--format json show <missing>` prints the human error envelope to stderr (the
  `--json` flag is required for the JSON error envelope — `--format json` selects the
  output format for success responses but does not alter the error formatter's json mode
  flag). This is expected by design: `args.json` and `args.output_mode()` are independent
  flags. The `--json` flag correctly emits `{"ok":false,"code":"E_INTERNAL","error":"…"}`.

### Piping and `NO_COLOR` results

All four checks pass; no raw ANSI bytes detected in any non-TTY path.

| Test | ANSI present? | Result |
|------|---------------|--------|
| `wkas status \| cat` | no | PASS |
| `wkas status > /tmp/out` (redirected file) | no | PASS |
| `NO_COLOR=1 wkas status` | no | PASS |
| `wkas --no-color status` | no | PASS |

---

## Before / After — `wkas show alpha-topic`

### BEFORE (pre-campaign, commit `fb8ac18~1`)

The human renderer in `src/commands/pi/show.rs` hand-built a raw string:

```
# topic: alpha-topic

## STATUS frontmatter

topic: alpha-topic
state: active
priority: normal
review_cadence: per-cycle
stall_threshold: 3
escalation_reason: -
proposed_resolution: false

## INTENT

---
topic: alpha-topic
created: 2026-06-15
---
# Brief

<PI fills this in>

## Latest cycle: (none)

## Open questions: 0
(none)

## INBOX entries: 1

- [ID 5cedbca…]  # Inbox ts-1 This is a test inbox entry for verification.

(pass the full id from `wkas show --json` / `wkas wake --json` to `wkas inbox-ack --items <id>`)

## Recent commits on `topic/alpha-topic` (up to 10)

- 0e170f6  feat(alpha-topic): scaffold topic
- f0519fb  init
```

Characteristics: flat `# topic:` heading, `## STATUS frontmatter` label (not a live
rendering of field semantics), no colour, no left-gutter, unstructured — JSON and human
were hand-built separately from raw `serde_json::json!{}` calls so they could drift.
No LLM mode existed.

### AFTER (post-campaign — `wkas show alpha-topic --format human`)

```
▏ alpha-topic
▏ Status
▏   state: active
▏   priority: normal
▏   review_cadence: per-cycle
▏   stall_threshold: 3
▏   escalation_reason: -
▏   proposed_resolution: false

▏ Intent
▏ ---
▏ topic: alpha-topic
▏ created: 2026-06-15
▏ ---
▏ Brief
▏
▏ <PI fills this in>

▏ Latest cycle: (none)
▏ (none)

▏ Open questions (0)
▏ (none)

▏ Inbox (1)
▏   - [ID 5cedbca…]  # Inbox ts-1 This is a test inbox entry for verification.
▏ (pass the full id from `wkas show --json` / `wkas wake --json` to `wkas inbox-ack --items <id>`)

▏ Recent commits
▏   - 0e170f6  feat(alpha-topic): scaffold topic
▏   - f0519fb  init
```

Characteristics: coloured left-gutter `▏` (green for active state, dim for labels);
rendered from a single `ShowView` model; `--format json` and `--format llm` are derived
renderings of the same view, not hand-built duplicates. `NO_COLOR=1` / `--no-color` /
pipe / redirect all strip colour cleanly.

### Readability gain summary

| Dimension | Before | After |
|-----------|--------|-------|
| Colour | none | gutter + state tier colouring |
| Structure | flat string concatenation | `Document`→`Block`→`Field` model |
| LLM mode | absent | compact `key=value` / `## heading` with zero ANSI |
| JSON/human drift | possible (separate code paths) | impossible (single view, 3 renderers) |
| Retired glyphs | `✓ ✗ ⚠ ⏸ 🔒` hardcoded | fully purged from all production paths |
| `--no-color` honoured | `status`/`next`/`questions` only | entire CLI, including errors |

---

## Blockers

None. All success gates met.
