# wkas_ux — Architecture: render-from-model output UX refactor (v0)

Date: 2026-06-15

---
type: architecture
title: Render-from-model refactor + output design canon for the wkas CLI
tag: output-ux
effort: L
reversibility: review-only
evidence: source read of wkas/src (all command handlers, ux/, main.rs) + tests/
spotted-during: PI request to enrich wkas CLI output UX (PI + shared + LLM commands)
date: 2026-06-15
status: open
---

## TL;DR

Most `wkas` commands print raw, uncoloured, unstructured text. Only `status`, `next`, and
`questions` carry colour today — and they use an *older* `Styler` helper, while a richer
`ux::color` module (isatty + `NO_COLOR` + `LS_COLORS` + `paint_state`/`paint_path`) sits as
**dead code with zero consumers**. The root cause is architectural: **there is no single
source of truth for output** — every command hand-builds its human string *and* a separate
`json!{}`, so they drift and a third (LLM) face is impossible to add cleanly. The fix:
each command builds one typed `ViewModel`; `JsonRenderer` / `HumanRenderer` / `LlmRenderer`
are renders of it. A co-designed **output canon** (`__canons__/wkas-output-ux/`) governs the
human face: ANSI named colour roles, a coloured left-gutter `▏`, words-not-emoji. Execution
is unfolded in `__roadmap__/wkas-output-ux/`. This report is R01 for that roadmap.

## Current-state catalog

| Command | Today | Colour | `--no-color`? | Opportunity |
|---|---|---|---|---|
| `status` | padded table, painted state, stall `⚠`/`✗` | ✅ Styler | ✅ | gold standard; migrate to shared renderer + fix isatty |
| `next` | ranked list, painted winner | ✅ Styler | ✅ | migrate |
| `questions` | digest + table, painted | ✅ Styler | ✅ | migrate; keep `[soft]` + headers |
| `show` | plain markdown, raw embedded bodies | ❌ | ❌ | **biggest win**: headings, painted state, KV, rendered bodies |
| `search-reports` | `path [topic=,name=]` + raw lines | ❌ | ❌ | coloured paths, match highlight, per-file grouping |
| `log` | plain markdown + cycle rows | ❌ | ❌ | headings, outcome words, rendered bodies |
| `validate` | plain violations | ❌ | ❌ | per-topic grouping, severity words, coloured codes/paths |
| `repair` | plain plan/summary | ❌ | ❌ | diff-style plan, applied/skipped callouts |
| `diff` | diff sections (`println!`) | ❌ | ❌ | coloured `+/-`, route through renderer |
| `wake` | selection/manifest (`println!`) | ❌ | ❌ | fix non-canonical `×`; structured block |
| 13 mutating cmds | `✓ verb obj: details` | ❌ | n/a | green gutter + painted `from → to` |
| errors (all) | `wkas: error[CODE]: msg` | ❌ | n/a | red gutter + structured |

## Cross-cutting findings

1. **No single source of truth** — human + JSON hand-built separately per command.
2. **Two styling systems** — active `commands/pi/style.rs::Styler` (no isatty) vs dead
   `ux/color.rs::ColorConfig` (isatty + `LS_COLORS`), zero consumers.
3. **isatty not honored** by `Styler` → `wkas status > file` embeds raw ANSI.
4. **`--no-color` reaches only 3 commands** (dispatch in `main.rs`).
5. **Glyph drift** — `wake` uses `×` (U+00D7), not the canonical set.
6. **`ux::color` is necessary but insufficient** — paints labels/paths only; no headings,
   sections, tables, lists, markdown-body, or LLM-compact rendering.

## Target architecture

`ViewModel` (typed, serde = single source of truth) → `{JsonRenderer | HumanRenderer |
LlmRenderer}`. New `src/ux/render/{doc,human,llm,markdown}.rs`: a semantic `Document` block
tree (`Heading`/`Section`/`KeyValues`/`Table`/`List`/`Callout`/`Diff`/`Markdown`), `Field`
carrying semantic type (`State`/`Priority`/`Count`/`Id`/`Path`/`Outcome`). Consolidate onto
`ux::color` (absorb `Styler` tiers + isatty), delete `style.rs` after its 3 consumers
migrate. Add global `--format {human|json|llm}` (`--json` aliased) threaded to every handler.

## Design canon (R02)

`__canons__/wkas-output-ux/` — `00-tokens_v0.md` + `00-guidelines_v0.md`. Round-0 decisions
(co-designed): ANSI *named* colour roles (theme-honoring), coloured left-gutter `▏` as the
signature device, words+colour markers (retire `✓ ✗ ⚠ ⏸ 🔒`; keep `→`). Bertin-grounded:
state=hue, emphasis=value, hierarchy=indent. Live specimen:
`skills/working-async/scripts/wkas/docs/canon-demo.sh`.

## Contracts to preserve (tests)

`status` columns + JSON fields; `show` human `[ID <7hex>…]` + JSON 64-char sha256;
`questions` digest/table fields + `[soft]`; `ask` success string; single-line JSON
envelopes; per-state SGR. Glyph assertions (`⚠`/`✗`/`✓`) are updated in lockstep with the
canon during the sweep.

## What I am uncertain about

- Whether the embedded-markdown bodies (HANDOFF/WORKLOG/INTENT in `show`/`log`) need a real
  markdown→ANSI pass or whether minimal heading/bullet styling suffices — to be settled in
  the `renderers` node; `termimad` is a noted fallback.
- The exact `llm`-mode shape (field ordering, section markers) — to be co-designed before
  the sweep consumes it.
