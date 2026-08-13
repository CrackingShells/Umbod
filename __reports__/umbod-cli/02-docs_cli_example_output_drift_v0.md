# `docs/cli.md` examples show output the renderer cannot produce — Notice (v0)

Date: 2026-08-13

---
type: notice
title: docs/cli.md examples show a retired glyph
tag: gap
effort: M
reversibility: trivial — documentation only, no code path
evidence: verified
spotted-during: v0.8.1 docs realignment sweep, while correcting `--full`/`--show` help text and stale `wake` doc comments
date: 2026-08-13
status: open
---

## TL;DR
- `docs/cli.md` prints `✓` in 10 examples; the renderer never emits it.
- Found while fixing adjacent doc lies; the same file, different falsehood.
- Fixing needs each example re-verified against the binary, not find-and-replace.

## Context

Two independent authorities already forbid the glyph, so this is drift, not a
judgement call: canon `00-tokens_v0.md:81` retires `✓ ✗ ⚠ ⏸ 🔒`, and the crate has
tests asserting absence — `human.rs:783` iterates the retired set, and
`diff.rs:430` reads "no-change path must not emit ✓". The real success marker is
the `▏` gutter (U+258F) painted in the severity colour. So the code is right, the
tests defend it, and only the documentation is stale.

## Scope Delta

- 10 `✓` occurrences in `docs/cli.md` become the `▏` gutter form.
- Several state-change examples (`pause`, `priority`, …) omit the `<verb> topic <slug>:` prefix the real summary line carries — same sweep, same method.
- Every touched example gets re-verified against the built binary rather than edited by pattern, since v0.8.1 also changed the summary line to `<from → to> — <detail>`.
- No source, test, or canon change: this notice claims the docs are wrong, not the renderer.
- Possible durable follow-on: a doc test or `help_smoke`-style guard that fails when `docs/cli.md` contains a retired glyph, so the drift cannot silently return.

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | Readers stop learning an output format the CLI never produces; the retired-glyph prohibition becomes true everywhere, making `grep` for it a usable standing check. | v0.8.1 stays a strictly scoped patch on the questions surface. The examples' *substance* — flags, arguments, ordering, exit codes — was verified accurate during the sweep; only the decorative prefix is wrong, and no user has reported being misled by it. |
| **Cost** | ~10 examples plus the missing-prefix cases, each needing a real binary run to confirm; a mechanical find-and-replace would encode today's summary-line shape wrongly and produce a second generation of drift. | The single most-read CLI document keeps showing a glyph three separate authorities forbid, and the retired-glyph grep stays unusable as a check because it still returns hits. |

## If Accepted — Next Step

Open a dedicated thread scoped to `docs/cli.md` example fidelity: regenerate each example from the built binary, then add the retired-glyph guard so it cannot regress.

## If Declined — Next Step

Archive; revisit whenever `docs/cli.md` is next edited for substance, since the examples must be re-read at that point anyway.
