# wkas-output-ux — Token vocabulary

> Terminal-output canon for the `wkas` CLI. The web-oriented atoms of the
> `writing-design-canons` template are adapted to the terminal substrate:
> **colour = ANSI named SGR roles** (no hex), **type = SGR emphasis + case**
> (no font size/family), **spacing = indentation + column widths** (no px),
> **motion = absent**.

## Naming spirit

This canon uses **purpose / state-anchored** token naming. Rationale: `wkas` is a
domain-driven FSM tool; a token's name should say which *work state* or *role* it
serves, not which colour it is. All tokens follow this spirit; deviations are not
sanctioned.

## Colour roles

> Closed set. Each role names a **semantic ANSI colour**, never a hex value, so output
> renders under the user's terminal theme. Foreground unless noted. No additional roles
> or raw SGR colours are sanctioned without revising this doc.

| Token | Role | ANSI name | SGR | Legibility note |
|:---|:---|:---|:---|:---|
| `c.active` | active · ok · success | green | `32` | Legible on light + dark default backgrounds |
| `c.attention` | needs-pi-review · warn · near-stall | yellow | `33` | Reserve for *one* attention level; do not overuse |
| `c.reviewed` | pi-reviewed | cyan | `36` | Distinct from `c.path`; only ever on a state label |
| `c.halted` | blocked · stalled · error | red | `31` | Highest-salience role; never decorative |
| `c.dormant` | paused · closed · ids · meta | bright-black (grey) | `90` | The "recede" role; also for hashes/secondary text |
| `c.accent` | headings · topic name · structure | bold blue | `1;34` | Structure only, never a datum value |
| `c.label` | KV keys · table headers | dim | `2` | Value (emphasis), not hue — recedes the scaffolding |
| `c.path` | filesystem paths | cyan | `36` | Falls back to `LS_COLORS` palette when present |
| `c.value` | normal data text | default fg | `0` | The unstyled baseline |

> Closed set: 9 roles. To add one, revise this document. State hues number 5
> (`active`/`attention`/`reviewed`/`halted`/`dormant`) — within the ~10 hue maximum.

## Emphasis scale (terminal "typography")

> Closed set. There is no font size in a terminal; emphasis is carried by SGR
> attributes and letter case. No other attributes (italic, blink, reverse) are
> sanctioned.

| Token | Attribute | SGR | Use |
|:---|:---|:---|:---|
| `t.h1` | bold + `c.accent` | `1;34` | Topic title (one per `show`) |
| `t.h2` | bold | `1` | Section headings (`Status`, `Open questions`, …) — Title case |
| `t.primary` | normal weight | — | Data values |
| `t.label` | dim (`c.label`) | `2` | KV keys, table header row |
| `t.muted` | dim + `c.dormant` | `2;90` | Ids, hashes, de-emphasised secondary text |

> Case rule: headings are **Title case**, never UPPERCASE (shouting reads as
> unprofessional). No additional emphasis tokens are sanctioned.

## Layout scale

> Closed set. Spacing is indentation depth and column gaps, in space characters.

| Token | Value | Use |
|:---|:---|:---|
| `l.indent` | 2 spaces | One hierarchy level (KV under a section, item under a list) |
| `l.gutter-pad` | 1 space | Gap between the gutter bar and content |
| `l.col-gap` | 2 spaces | Minimum gap between table columns |
| `l.section-gap` | 1 blank line | Between top-level sections |

> No other indentation widths are sanctioned. Tables pad to the longest cell per
> column plus `l.col-gap`.

## Marker set

> Closed set. Markers are minimal and functional; status is a **coloured word**, not a
> glyph. Rationale: glyphs that merely restate what colour+word already convey read as
> toy-like (round-0 co-design decision).

| Token | Glyph | Role | Channel |
|:---|:---|:---|:---|
| `m.gutter` | `▏` (U+258F) | Left-edge bar; colour = state (on `show`) or severity (on summaries/errors) | hue + position |
| `m.transition` | `→` (U+2192) | State transition (`from → to`) — the **only** sanctioned standalone glyph | shape (functional) |
| `m.list` | `-` or `  ` indent | List item | position |
| `m.truncate` | ASCII `...` (three periods, U+002E ×3) | Table-cell truncation indicator when a column enforces a max width | shape (functional) |

> **Retired:** `✓ ✗ ⚠ ⏸ 🔒`. No emoji or decorative glyphs are sanctioned. To add a
> marker, revise this document and justify the channel it adds. The Unicode ellipsis
> `…` (U+2026) is likewise **forbidden** as a truncation indicator — `m.truncate` is
> ASCII-only so it never collides with the retired-glyph prohibition or the locked
> plain-text/width-math discipline used to pad table columns.

## Motion timings

Not applicable — terminal output has no motion.
