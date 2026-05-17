# wkas_ux — Notice: Support file-input and `$EDITOR` modes for `wkas inbox` long notes (v0)

Date: 2026-05-10

---
type: notice
title: Support file-input and $EDITOR modes for wkas inbox long notes
tag: improvement
effort: S
reversibility: easy (additive forms; existing --append unchanged)
evidence: anecdotal
spotted-during: PI INBOX authoring during V0 walkthrough — long contextual notes awkward to compose at the CLI prompt due to shell-quoting friction with the single --append "<text>" form
date: 2026-05-10
status: open
---

## TL;DR
- Add `--append-file <path>` and a no-flag `$EDITOR` mode to `wkas inbox`.
- PI authoring friction during V0 discourages the long contextual notes that steer agents.
- ~50 LoC + 3 tests; existing `--append "..."` form unchanged; no storage-shape change.

## Context

The current `wkas inbox <topic> --append "<text>"` form forces multi-line PI commentary through shell quoting, awkward enough that the PI defaults to terse one-liners. The cycle agent's steering quality is sensitive to the contextual depth of INBOX entries — sparse notes produce shallow next-cycle plans. Mirroring `git commit`'s editor-mode pattern unlocks natural authoring without altering the on-disk INBOX entry shape, the SHA-256 id contract, or any downstream parser.

A parallel proposal — adding explicit `--title` / `--subtitle` flags for structured entries — was considered and declined: INBOX entries are already free-form Markdown, so the PI can author headings (`# title`, `## subtitle`) inline; structured CLI flags would create two parallel entry shapes (CLI-structured vs free-form Markdown) without semantic gain.

## Scope Delta

- New flag `--append-file <path>`: open the file, read bytes (text only; refuse on binary content), atomically append as a single INBOX entry via the existing flock-protected `append_inbox` helper.
- New no-flag form (`wkas inbox <topic>` with no `--append*` argument): spawn `$VISUAL` / `$EDITOR` / `vi` (in that order); on save+exit, append the buffer as one entry. Empty buffer → abort with `note: empty INBOX entry; nothing appended`. No ghost entries.
- Mutual exclusivity: refuse if both `--append` and `--append-file` are passed; same when no-flag editor mode is combined with either.
- Existing `--append "<text>"` form unchanged. Existing storage shape, hashing, ack flow: unchanged.
- `--help` text grows by ~6 lines (one example per new mode).

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | PI authoring friction drops; long contextual notes become natural to compose; deeper context flows to cycle agents → better next-cycle steering; the `git commit` pattern is familiar and lowers learning curve | Current `--append "..."` already supports multi-line via `$(cat <<EOF…EOF)`; shell-fluent PIs can already author long notes; the API surface stays minimal |
| **Cost** | New surface on `wkas inbox`; one more thing to document in `--help`; `$EDITOR` resolution adds a platform consideration (no `vi` fallback on Windows); empty-buffer-abort is one more error path; 3 new tests | PI continues authoring terse one-liners by default; long notes either get composed elsewhere and pasted (with shell-quoting noise) or skipped entirely; some PIs give up on rich INBOX commentary, which degrades agent steering quality across cycles |

## If Accepted — Next Step

Open `task/inbox-append-file-and-editor-modes`. Implementation lives in `src/commands/pi/inbox.rs` (where `--append` already is). Reuse `append_inbox` helper unchanged. Three tests: `--append-file` happy-path; `$EDITOR` happy-path with stubbed editor; empty-buffer-abort. Dispatch rust-conventions agent + verifier.

## If Declined — Next Step

Archive. Document the shell here-doc workaround in `wkas-cli.md`:

```
wkas inbox <topic> --append "$(cat <<'EOF'
…multi-line content…
EOF
)"
```

PIs comfortable with shell carry on; the rest converge on terse notes.
