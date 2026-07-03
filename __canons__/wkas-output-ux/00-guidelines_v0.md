# wkas-output-ux — Guidelines (round 0)

Prescriptive production rules for every `wkas` command renderer. Cites tokens from
[`00-tokens_v0.md`](00-tokens_v0.md); never redefines them. Channel assignments and
anti-patterns are drawn from the `writing-design-canons` Bertin primer (§A.4–§A.7).

**Chapter list & tiers** (chapter-splitting test passed — each has its own closed sets,
prohibitions, and is self-readable):

| # | Chapter | Tier |
|:--|:--|:--|
| 1 | Colour application | Atoms |
| 2 | Output modes | System-level invariant |
| 3 | Typography & hierarchy | Element-level |
| 4 | Gutter & markers | Element-level |
| 5 | Composition: tables, lists & blocks | Compositional |

---

## Chapter 1 — Colour application

### Header rule
Colour encodes exactly one thing — *work state / severity* — via the closed `c.*` role
set; never use colour decoratively.

### Fixed vs free
| Aspect | Status |
|:---|:---|
| Role→hue mapping | Locked at the `c.*` table in `tokens.md` |
| Which datum is coloured | Locked: state labels, severity, paths, accents only |
| Background colour | Locked: never set — inherit the terminal's |

### Channel assignment (Bertin)
| Property | Data type | Channel | Level | Closed set | Rationale |
|:---|:---|:---|:---|:---|:---|
| Topic state | categorical (7 states→5 hues) | hue | selective | `{c.active, c.attention, c.reviewed, c.halted, c.dormant}` | §A.5: hue recommended for categorical ≤~10. §A.6: 5 ≤ ~10 hue max. |
| Severity | categorical (ok/warn/error) | hue | selective | `{c.active, c.attention, c.halted}` | §A.4: hue is an identity channel for categories. |

### Hard prohibitions
- Never rank by hue — *hue-for-ranking* (§A.7): hue is associative, not ordered; stall
  magnitude is shown by the `n/threshold` count + word, not a colour gradient.
- Never use a non-`c.*` raw SGR colour — the palette is closed (`tokens.md`).
- Never colour a datum that is not a state/severity/path/accent — colour must stay a
  reliable selective signal.

### Side-by-side specimens
**Correct vs forbidden — encoding stall pressure:**
- Correct: `2/3 near-stall` with the word + count in `c.attention`; the *number* carries
  magnitude.
- Forbidden: a green→yellow→red gradient on the stall cell — *hue-for-ranking*; viewers
  cannot read ratio from hue.

---

## Chapter 2 — Output modes

### Header rule
Every command renders one `ViewModel` into exactly one of three modes —
`human`, `json`, `llm` — selected by `--format` (default `human`; `--json` is an alias).

### Fixed vs free
| Aspect | Status |
|:---|:---|
| Mode set | Locked: `{human, json, llm}` |
| Colour-decision order | Locked: `--no-color` → `NO_COLOR` → isatty → on |
| JSON schema | Locked per command (serde field names; envelopes single-line) |

### Channel assignment (Bertin)
| Property | Data type | Channel | Level | Closed set | Rationale |
|:---|:---|:---|:---|:---|:---|
| Output mode | categorical (3) | n/a (structural) | — | `{human, json, llm}` | Not a visual channel — a render target; listed for completeness. |

### Hard prohibitions
- Never emit colour bytes in `json` mode — corrupts machine parsing.
- Never emit colour when stdout is not a TTY, unless a test force-enables via
  `detect_for_writer` — *unstated double-encoding* of intent (§A.7): piping must be clean.
- Never let `human` and `json` drift — both derive from the one `ViewModel`; if they can
  diverge, the model is wrong.
- `llm` mode is terse and **uncoloured**: flat `key: value` lines, stable section labels,
  no padding/gutter — token-efficiency over aesthetics.

### Side-by-side specimens
**Correct vs forbidden — `wkas status > file`:**
- Correct: isatty false → no escapes; the file holds plain text.
- Forbidden: raw `\033[33m…` bytes written to the file (today's `Styler` bug).

---

## Chapter 3 — Typography & hierarchy

### Header rule
Emphasis is carried by SGR *value* (bold/normal/dim) and hierarchy by *position*
(indent); never by hue.

### Fixed vs free
| Aspect | Status |
|:---|:---|
| Heading weights | Locked: `t.h1` (bold+accent), `t.h2` (bold) from `tokens.md` |
| KV key style | Locked: `t.label` (dim) |
| Indent unit | Locked: `l.indent` (2 spaces) |
| Case | Locked: Title case; UPPERCASE forbidden |

### Channel assignment (Bertin)
| Property | Data type | Channel | Level | Closed set | Rationale |
|:---|:---|:---|:---|:---|:---|
| Emphasis (primary/secondary/muted) | ordinal (3) | value | ordered | `{bold, normal, dim}` | §A.4: value is a magnitude channel for ordinal; §A.5: value recommended for ordinal. |
| Nesting depth | ordinal | position (indent) | ordered | `{0, 1, 2}×l.indent` | §A.3: position is the most accurate channel. |

### Hard prohibitions
- Never encode emphasis with hue — reserves hue for state (avoids *unstated
  double-encoding*, §A.7).
- Never UPPERCASE for emphasis — case is not in the closed emphasis set; reads as shouting.
- Never nest deeper than 2 indent levels in human output — beyond that, position stops
  reading as hierarchy.

### Side-by-side specimens
**Correct vs forbidden — a section heading:**
- Correct: `Status` in `t.h2` (bold), KV keys beneath in `t.label` (dim), values plain.
- Forbidden: `STATUS` in yellow — UPPERCASE + a state hue used as decoration.

---

## Chapter 4 — Gutter & markers

### Header rule
A single coloured left-gutter bar `▏` carries state (on `show`) or severity (on
summaries/errors); the only other glyph is the `→` transition arrow.

### Fixed vs free
| Aspect | Status |
|:---|:---|
| Gutter glyph | Locked: `m.gutter` `▏` + `l.gutter-pad` |
| Gutter colour | Variable — consumer picks the matching `c.*` state/severity role |
| Marker set | Locked: `{▏, →}` only; words otherwise |

### Channel assignment (Bertin)
| Property | Data type | Channel | Level | Closed set | Rationale |
|:---|:---|:---|:---|:---|:---|
| Block state/severity | categorical | hue + position (gutter) | selective | `c.*` roles | §A.5: hue for categorical; position reinforces grouping (associative). |
| Status word | categorical | text (+ hue) | selective | state/severity words | A word is unambiguous; hue makes it scannable. |

### Hard prohibitions
- Never use `✓ ✗ ⚠ ⏸ 🔒` or any emoji — retired round 0; status is a coloured word.
- Never add a second standalone glyph beyond `→` without revising `tokens.md`.
- The gutter hue duplicates the state word — this **double-encoding is intentional**
  (scannability + colour-blind word fallback), declared here per §A.7.

### Side-by-side specimens
**Correct vs forbidden — a successful `pause`:**
- Correct: green `▏` gutter + `paused crp-… needs-pi-review → paused`.
- Forbidden: `✓ paused …` — retired glyph; the green gutter is the success signal.

---

## Chapter 5 — Composition: tables, lists & blocks

### Header rule
Tabular data aligns on a common scale (padded columns); lists and KV blocks indent one
`l.indent` level; empty sets render as a dim `(none)`.

### Fixed vs free
| Aspect | Status |
|:---|:---|
| Column alignment | Locked: left-pad to longest cell + `l.col-gap`; header in `t.label` |
| State column | Locked: the one column coloured by `c.*` |
| Empty state | Locked: `(none)` in `t.muted` |
| Diff `+`/`-` | Locked: `c.active` for `+`, `c.halted` for `-` |
| Column width cap | Free: a table MAY cap a column's width instead of widening to its longest cell |

### Max-column-width cap (added post-round-0)
Tables whose columns carry free-form text (prompts, HANDOFF summaries) may set a
per-column max width instead of widening uncapped to the longest cell — an uncapped
free-text column produces a hundred-character whitespace run after the header, which
reads as broken layout rather than a table.

- Truncate the *plain* cell text to the cap **before** applying colour, so the
  truncation length and the padded column width agree (same discipline as "pad the
  plain text, then wrap in colour" above).
- The truncation indicator is ASCII `"..."` (three periods), appended after cutting the
  plain text down to `cap - 3` characters. Degrade gracefully (no ellipsis) when the cap
  itself is too small to fit one.
- The state column (the one hue column, see above) is exempt from capping — its labels
  are short by construction and it is the table's selective-reading anchor.
- Machine faces (`llm`, `json`) ignore any column-width cap and always emit the full,
  untruncated text — the cap is a human-terminal legibility affordance only, never a
  data-loss point for a machine consumer.

### Channel assignment (Bertin)
| Property | Data type | Channel | Level | Closed set | Rationale |
|:---|:---|:---|:---|:---|:---|
| Row values | mixed | position (common-scale columns) | quantitative | aligned columns | §A.3: position on a common scale is the most accurate channel. |
| Diff polarity | categorical (add/del) | hue | selective | `{c.active, c.halted}` | §A.5: hue for 2 categories. |

### Hard prohibitions
- Never let ANSI escape bytes break column width math — pad the *plain* text, then wrap
  in colour (reuse `status.rs::display_padded`).
- Never colour more than one column of a table by hue — multiple hue columns destroy
  selective reading.
- Never area-encode a count (e.g. repeated bars) — *area-for-ratio* (§A.7); print the
  number.

### Side-by-side specimens
**Correct vs forbidden — `wkas status` table:**
- Correct: dim header row; one `state` column in `c.*`; counts as plain numbers;
  `paused` row in `c.dormant`.
- Forbidden: every column tinted a different hue — no column reads as the selective
  signal; looks like a toy.

### Full-read / card layout (`questions --full`)

A dense table is the *scan* shape; a reading pass over full prompt text needs a
different composition. `umbod questions --full` renders one card per question — a
`Section` per row — instead of a fixed-width table row, without inventing a new
colour role or marker.

| Aspect | Status |
|:---|:---|
| Card unit | One `Section` per question; title = id (+ `[soft]` marker when applicable) |
| Prose wrap | Locked: the full prompt wraps to render width — never truncated, never on one line |
| Card gutter | Locked: the single hue carrier for the card — analogue of the table's one-hue-column rule; title and KV values stay uncoloured |
| Card spacing | Locked: `l.section-gap` between cards, same as any other `Section` |
| Machine faces | Locked: `--json` / `--format llm` emit full text always; `--full` changes **only** the `human` composition — byte-identical machine output with or without the flag |

This is the card-view analogue of the table's "colour at most one column" rule: a
card has exactly one coloured element (the gutter), never two independent hues
competing for attention inside the same card.
