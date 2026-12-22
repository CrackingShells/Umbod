# umbod-inbox-parity

## Context
Completes reminder `umbod-inbox-content-edit-commands`. A first version (branch at 0d3f65b, unreleased) added `N-NNN` entry keys, `--overwrite`, and targeted `--append` to `umbod inbox`. Review found data loss (`--overwrite` deletes text that follows an entry), two inbox parsers that disagree (`topics::parse_inbox` uses header pairs, `inbox_ack::split_entries` uses blank lines), `--re-cycle` silently ignored, no parity with `umbod answer`'s grammar, and inbox logic scattered over `topics.rs`, `pi/inbox.rs` and `llm/inbox_ack.rs`. This campaign consolidates everything into one `src/inbox.rs` and gives `umbod inbox` the `answer` grammar. Approved plan: `~/.claude/plans/reply-1-radiant-blum.md`.

## Goal
`umbod inbox` reaches parity with `umbod answer` on one inbox module that `show`, `inbox-ack` and every writer share.

## Pre-conditions
- [x] Integration branch `claude/goofy-mendel-2711c0` at or after 0d3f65b; `git status` clean.
- [x] Environment contract: running `cargo locate-project` inside a leaf worktree at `skills/umbod/scripts/umbod` resolves to that worktree, and `cargo test` reports per-suite `test result:` lines (measured 2026-12-22 in the inbox_model worktree: 65 suites, 1504 passed, 0 failed).

## Success Gates
- ⬜ `cargo test` (all suites) passes with 0 failed; `cargo clippy --all-targets` adds no warning in a touched file.
- ⬜ Exactly one INBOX parser exists: `src/inbox.rs`; `split_entries`, `parse_inbox`, `render_inbox_from_entries`, `append_inbox` are gone.
- ⬜ `umbod inbox` accepts the plan's target surface, and every refusal row; the legacy `<topic> --append` shape still works.
- ⬜ `umbod show` exposes entry keys; `inbox-ack` accepts SHA and `N-` keys and refuses a stale SHA.
- ⬜ No `fn confirm_` added by the campaign (`tests/cmd_discover.rs` has unrelated `confirm_*` tests); the inbox test suites are smaller than at 0d3f65b.
- ⬜ Docs and e2e scripts use the new surface; `tests/e2e/*.sh` pass.

## Gotchas
- Decision (Eliott, 2026-12-22): Command surface: `-t PATTERN`, positional `TEXT`, `-i KEY`, `--add` / `--replace` / `--remove` (hard delete); `-a/--append` kept as a hidden legacy alias.
- Decision (Eliott, 2026-12-22): Entries are blank-line-separated blocks (folder-spec §7); umbod collapses blank lines inside TEXT.
- Decision (Eliott, 2026-12-22): `inbox-ack` keeps the SHA as the agent's guarded token and also accepts a bare `N-` key (unguarded). Keys restart each round (`max+1` of the live keys).
- Decision (Eliott, 2026-12-22): INBOX is written only through umbod. Legacy unkeyed blocks on disk stay readable and ackable by SHA, but `-i` can't target them.
- `~/.claude/skills/umbod` symlinks to the **main** checkout: build and test inside the leaf worktree's own `skills/umbod/scripts/umbod`, or the evidence measures the wrong tree.
- Each leaf worktree gets its own target dir, made as an APFS clone (`cp -cR`, about 0 bytes on disk) of the main checkout's `target/`. A shared target dir would let parallel worktrees overwrite each other's `target/debug/umbod` binary, which the CLI tests spawn. Delete the clone when the leaf merges.
- The CHANGELOG, version bump and tag are a post-merge release step on `main`, not a leaf.
- Tests follow the approved Test plan (guards G1–G8): refactor before adding; confirms are named `confirm_*` and deleted before merge.

## Status
```mermaid
graph TD
    inbox_model[Inbox model: one parser, one writer]:::inprogress
    surfaces[Surfaces: inbox CLI, ack and show]:::planned
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `inbox_model.md` | 📄 Leaf Task | 🔄 In Progress |
| `surfaces/` | 📁 Directory | ⬜ Planned |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
