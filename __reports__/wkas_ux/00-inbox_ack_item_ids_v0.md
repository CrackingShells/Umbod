# wkas_ux — Notice: Surface inbox-item SHA-256 ids in `wake` / `show` (v0)

Date: 2026-05-08

---
type: notice
title: Surface inbox-item SHA-256 ids in `wkas wake` and `wkas show`
tag: improvement
effort: S
reversibility: easy (additive output field; no breaking change)
evidence: observed
spotted-during: V0 walkthrough cycle-0 — both test_2 and test_3 runs hit the same id-format friction; agent first tried `--items i1`, failed, then read `wkas show` + source code to derive the SHA-256 hex format
date: 2026-05-08
status: accepted
accepted: 2026-05-10
acceptance-evidence: V0 walkthrough cycle-1 on test_3 reproduced the same friction loop (4 inbox-ack retries spanning ~95s, including a colgrep over wkas source to recover the SHA-256 format). The analyzer flagged the retry cluster automatically. Friction surfacing in two consecutive cycles is the trigger for promotion.
---

## TL;DR
- Show each INBOX entry's SHA-256 id in `wkas wake` and `wkas show` output.
- Two consecutive cycle-0 runs hit the same recovery loop on this gap.
- Cost: one short id line per INBOX entry; a small additive output field.

## Context

The `wkas inbox-ack --items <id>` command requires the lowercase 64-char SHA-256 hex digest of each entry's normalized text. The format is documented only in the `inbox_ack.rs` module comment; `--help`, `wkas wake`, and `wkas show` all omit it. Both walkthrough cycle-0 runs (test_2 with the pre-fix wkas, test_3 with the post-fix wkas) reached this gap and self-recovered only by reading source code. The friction is bounded but recurring — every fresh-context agent re-discovers it.

## Scope Delta

- Add an `inbox` array to `wkas wake --json` output, each entry: `{ id: <sha256>, preview: <first 60 chars>, full_text: <verbatim> }`.
- Mirror the array in `wkas show <topic> --json`.
- Human-mode `wkas show`: prefix each INBOX entry with a short-form id (`abc1234…  <preview>`) so the agent can grep without parsing JSON.
- Extend `wkas inbox-ack --help` with one concrete example showing a real id and a single line: "ids come from `wkas wake` / `wkas show` output".
- Optional follow-on: accept short-prefix ids in `--items` when unambiguous (`--items abc1234`) with full-hash fallback.

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | Cycle agents land on the right id format on first try; removes a recurring friction point; agent-facing API self-documents | The pre-A1 wkas already provides cycle-correct semantics; agents demonstrably self-recover in 2-3 tool calls; the V0 walkthrough's data-collection value isn't blocked |
| **Cost** | Slight output verbosity (one short line per INBOX entry in human mode; a JSON field in machine mode); two doc-comment / help-text edits; a small surface addition for downstream consumers of `show` / `wake` JSON | The same recovery loop continues to surface in every fresh-context walkthrough; the discovery cost is paid by every new PI and every new cycle agent |

## If Accepted — Next Step

Open a small fix branch (`task/inbox-ack-surface-item-ids`), extend the `wake` and `show` output schemas, update `wkas inbox-ack --help`, add a regression test that exercises the new field, merge to milestone.

## If Declined — Next Step

Archive. The friction is bounded and self-recoverable; the cost of declining is one extra tool call per fresh agent.
