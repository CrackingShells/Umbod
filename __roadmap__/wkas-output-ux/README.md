# wkas-output-ux

## Context
Enrich the `wkas` CLI output UX (PI, shared, and LLM commands) by replacing per-command
hand-built strings + JSON with a single render-from-model architecture. Depends on two
reference documents: **R01** the architecture & catalog report
([`__reports__/wkas_ux/04-output_ux_architecture_v0.md`](../../__reports__/wkas_ux/04-output_ux_architecture_v0.md))
and **R02** the design canon ([`__canons__/wkas-output-ux/`](../../__canons__/wkas-output-ux/),
round-0 authored). Produces a consistent human / JSON / LLM output surface across every command.

## Goal
Every `wkas` command renders one typed `ViewModel` into human / JSON / LLM modes, styled by the ratified output canon.

## Pre-conditions
- [ ] R01 architecture report exists and is current (`__reports__/wkas_ux/04-…`).
- [ ] R02 design canon round-0 exists and is PI-ratified (`__canons__/wkas-output-ux/`).
- [ ] `cargo test` green on the crate before the sweep begins.

## Success Gates
- ⬜ No command hand-builds human + JSON separately — both derive from one `ViewModel`.
- ⬜ `commands/pi/style.rs` (the duplicate `Styler`) is deleted; `mod ux` is no longer `dead_code`.
- ⬜ `--format {human|json|llm}` works on every command; `--no-color`/`NO_COLOR`/isatty honored everywhere.
- ⬜ Output matches the canon (no retired glyphs; gutter + words + ANSI named roles).
- ⬜ `cargo test` + `cargo clippy` clean; existing contract tests pass (glyph assertions updated to canon).

## Status
```mermaid
graph TD
    architecture[Render-from-model foundation]:::inprogress
    design-canon[Output design canon]:::done
    implementation[Renderers + per-command sweep]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `architecture.md` | 📄 Leaf Task | 🔄 In Progress |
| `design-canon.md` | 📄 Leaf Task | ✅ Done |
| `implementation/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
