# Canon — wkas-output-ux

The authoritative reference for `wkas` CLI **terminal output**: semantic ANSI colour
roles, terminal "typography" (SGR emphasis + case), the left-gutter device, and the
prescriptive production rules every command renderer follows. Consumed by the
render-from-model refactor (`__roadmap__/wkas-output-ux/`).

Live specimen: [`skills/working-async/scripts/wkas/docs/canon-demo.sh`](../../skills/working-async/scripts/wkas/docs/canon-demo.sh)
— paste & run to see the canon under your terminal theme.

## Docs

| Round | Layer | File | Latest |
|:--|:--|:--|:--|
| 00 | token-vocabulary | [00-tokens_v0.md](00-tokens_v0.md) | ✅ |
| 00 | actionable-guidelines | [00-guidelines_v0.md](00-guidelines_v0.md) | ✅ |

## Round 0 — co-designed decisions

1. **Colour basis = ANSI named roles** (theme-honoring; no hex).
2. **Signature device = coloured left-gutter bar `▏`** (state on `show`; severity on
   summaries/errors).
3. **Markers = words + colour only** — `✓ ✗ ⚠ ⏸ 🔒` retired; the only glyph is `→`.
4. Bertin grounding: state = hue (categorical), emphasis = value (bold/dim), hierarchy =
   indent (position).

Identity and consumption-guide layers are intentionally omitted at round 0 — the system
entered at `token-vocabulary` with a clear visual sense (per the skill's
enter-at-any-layer contract).
