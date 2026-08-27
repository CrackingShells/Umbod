# umbod v0.9.2 — Exit-Code Truthfulness

## Context
Root of the v0.9.2 patch campaign. `umbod`'s exit code is decided by `format_error`
(`skills/umbod/scripts/umbod/src/main.rs:154`), which walks the `anyhow::Error` chain for a
`downcast_ref::<UmbodError>()` and otherwise falls back to a hardcoded `("E_INTERNAL", 15)`.
Round 04 inventoried 36 call sites that raise a bare `anyhow!(...)` or a `.with_context(...)`-wrapped
raw error where `docs/cli.md` already promises `E_REFUSED` (7), `E_NOTFOUND` (4) or `E_ARGUMENT` (8),
plus 13 `docs/cli.md` claims wrong for unrelated reasons. This campaign closes both and collapses the
four competing error-mapping idioms into one seam. Consumes the three round-04 reports under
`__reports__/umbod-cli/`; produces the v0.9.2 release content.

## Reference Documents
- [R01 untyped-error inventory](../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the 36-site file:line inventory grouped by target variant
- [R02 shared find_topic notice](../../__reports__/umbod-cli/04-shared_find_topic_helper_notice_v0.md) — accept/decline on consolidating the topic lookup
- [R03 docs accuracy notice](../../__reports__/umbod-cli/04-docs_exit_code_accuracy_notice_v0.md) — the 13 doc claims that do not match behavior
- [R04 semver policy](../../skills/umbod/scripts/umbod/docs/semver-policy.md) — why no commit here may be typed `feat`
- [R05 release runbook](../../skills/umbod/scripts/umbod/docs/release.md) — the bump/tag sequence run on `main` after merge

## Goal
Make every exit code `docs/cli.md` documents either actually fire or stop being documented, while shrinking the error-mapping surface rather than adding to it.

## Pre-conditions
- [x] Integration branch `claude/v0-9-2-bug-fixes-696d33` exists and is level with `main`
- [x] Environment contract measured: `cargo metadata --no-deps` reports `workspace_root` = the task worktree's own `skills/umbod/scripts/umbod`, never the `~/.claude/skills/umbod` symlink (which resolves to the main checkout at `/Users/hacker/Documents/explore/async_work_style/skills/umbod`)
- [x] Three round-04 reports read; their three false premises recorded in Gotchas
- [x] Baseline `cargo test --no-fail-fast` green on the integration branch: 1284 passed, zero `test result: FAILED`, measured 2026-08-27 before any dispatch

## Success Gates
- ✅ `cargo test --no-fail-fast` reports zero `test result: FAILED` across all binaries (1355 passed, zero warnings)
- ✅ Exhaustive `anyhow!` sweep of `src/` is down from 42 sites to 12, each individually justified as legitimately `Internal` (invariants, I/O, GitOpsError wraps, and one already-typed boxing site)
- ✅ `bash tests/e2e/08_exit_codes.sh` passes with 15 assertions covering real process exit codes 4, 7, 8 and 2, including the two R01 regression captures
- ✅ `cargo run --example regen_docs -- --check` passes
- ✅ `umbod close nonexistent-topic` and `umbod priority nonexistent-topic high` both exit 4 (both were 15), pinned at the process boundary
- ⬜ `git cliff --bumped-version --include-path "skills/umbod/**"` computes exactly `v0.9.2`
- ✅ No commit in the campaign uses the `feat` type

## Gotchas
**THREE PREMISES IN THE ROUND-04 REPORTS ARE FALSE — implementers must report spec defects, not implement them faithfully.**
(1) R02's "9 duplicated `find_topic` helpers" is wrong. Only 4 files carry a named `fn find_topic` (`llm/begin_cycle.rs`, `llm/inbox_ack.rs`, `llm/diff.rs`, `pi/inbox.rs`); 4 more inline the same logic (`llm/abort_cycle.rs`, `pi/show.rs`, `llm/finish_cycle.rs`, `shared/log.rs`). The 9th, `pi/repair.rs:188`, is a DIFFERENT operation — it filters `Vec<ValidationReport>` on `.topic` and never enumerates topics. The shared helper covers 8 sites; `repair.rs` gets a local fix.
(2) R01 scopes the `TopicsError` gap to `umbod status`; in fact all 14 `enumerate_topics` callers discard the typed error with the byte-identical context string.
(3) `src/paths.rs:46-54` justifies refusing a blanket `From<NotADirectory>` by citing the `ask.rs`/`answer.rs` divergence as precedent. That citation does not hold: all four `require_existing_dir` callers map to `NotFound` unanimously. The divergence it cites was itself accidental — `eadc7b1` and `b15f74c` were authored ten minutes apart in one session, neither referencing the other.
**LAYERING.** `src/state.rs`, `src/topics.rs` and `src/validate.rs` import zero `crate::ux::error` and zero `anyhow` — a deliberately UX-agnostic domain layer. New `From<_> for UmbodError` impls go in `src/ux/error.rs` (which imports only `thiserror`), pointing dependencies downward. Do NOT add `UmbodError` to the domain modules.
**`?` DOES NOT TRIGGER THESE IMPLS.** Handlers return `anyhow::Result<T>`, so `?` on a `Result<_, StatusError>` resolves `From<StatusError> for anyhow::Error` via anyhow's blanket impl and never consults `From<StatusError> for UmbodError`. Every call site must write `.map_err(UmbodError::from)?` explicitly. This is intentional: exit codes are a contract scripts branch on (`docs/cli.md:266`), so the choice stays visible in the diff.
**EXHAUSTIVE MAPPING REVERSES PART OF `f690266`.** That commit deliberately mapped only `StatusError::Io` + `NotFound`, leaving malformed frontmatter on exit 15 — so a corrupted `QUESTIONS.md` exits 2 today while a corrupted `STATUS.md` exits 15. The exhaustive mapping is adopted because `UmbodError::SchemaInvalid`'s own doc comment reads "STATUS / INTENT / HANDOFF frontmatter failed schema validation". This creates NEW `E_SCHEMA` claims that `docs_exit_code_accuracy` owns documenting.
**PRESERVING THE SLUG — `format_error` prints the WHOLE chain, and only ONE site actually regresses.** `main.rs:160` builds its message as `format!("{err:#}")`, anyhow's alternate form, which renders every `.context(...)` layer as well as the root `UmbodError`'s `Display`. Verified empirically: `Err(UmbodError::NotFound("topic not found: no STATUS.md at X")).context("topic \`foo\`")` renders as ``topic `foo`: topic not found: no STATUS.md at X``, and `downcast_ref` STILL finds the `UmbodError` — because `main.rs:154` walks `err.chain().find_map(...)` rather than downcasting the outer error. Do not change that walk to a bare downcast; it is what keeps context-wrapping safe. The JSON path uses the same string, so `--json` carries the chain identically.
CORRECTED COUNT — an earlier version of this note said FIVE of the 6 `parse_status` sites already carried the slug. That was wrong, and it produced a real defect. The true breakdown: THREE carry the slug through an existing `.with_context(|| format!("... for topic \`{slug}\`"))` — `priority.rs`, `ack.rs`, `begin_cycle.rs`. At those, INTERLEAVE: put `.map_err(UmbodError::from)` BEFORE the existing context and leave it alone; do NOT add a second slug mention. ONE (`state_change.rs`) built the slug inside the `UmbodError` body and needed a fresh bare-slug context. And TWO (`finish_cycle.rs`, both sites) named the full `status_path` rather than the slug, so interleaving there rendered the PATH twice and the slug never — worse than the stutter this note exists to prevent. Those two were reworded by the coordinator to name the slug, matching the other three. LESSON for any similar mandate: verify the actual context TEXT at every site before asserting what it carries; "has a `.with_context`" is not the same as "names the slug".
Only `state_change.rs:59-71` truly regresses, because it builds the slug INSIDE the `UmbodError::NotFound` message body, which the generic `From` impl cannot reproduce. There, prefer a context layer whose wording does not restate "topic" (e.g. `.context(format!("\`{slug}\`"))`) so the rendered line reads cleanly rather than stuttering.
Note `expect_not_found` asserts only the variant and exit code, NEVER the message — a green suite is NOT evidence the slug survived. Render the message and read it.
**CONTEXT LOSS HAS A SECOND, QUIETER INSTANCE.** `TopicsError::StatusParse` is `#[error(transparent)]`, so delegating it via `.into()` loses nothing. But `ValidateError::Enumerate` is NOT transparent — it is `#[error("topic enumeration failed: {0}")]` — so `e.into()` DISCARDS that prefix, and a `NotFound` surfaced through `umbod validate`'s enumeration becomes indistinguishable from one raised anywhere else. Low severity, but if a `validate`/`repair` call site wants that framing, re-add it as context rather than assuming the delegation kept it.
**THE `SchemaInvalid` ARM CARRIES NO REPAIR HINT.** `map_questions_error` maps its malformed-file variants to `SchemaInvalid` AND appends "Run `umbod validate {topic}` then `umbod repair {topic}`." The new `From<StatusError>` malformed arm does not. Adding the equivalent hint at call sites that have the slug is a cheap consistency win; it is not required by any leaf's gates.
**ANNOTATION VOCABULARY.** The crate borrows Grit's annotation style: `// EXHAUSTIVE:`, `// BORROW:`, `// INDEX:`, `// EXPLICIT:`. Every new exhaustive `match` carries `// EXHAUSTIVE:`.
**PATCH-RELEASE CONSTRAINT.** `cliff.toml` bumps MINOR on any `^feat` commit. Use only `fix`, `refactor`, `docs`, `test`, `chore`, `rdm` or `report`.

## Status
```mermaid
graph TD
    error_taxonomy_conversions[Error Taxonomy Conversions]:::done
    shared_topic_resolution[Shared Topic Resolution]:::done
    git_ops_shared_helpers[Git Ops Shared Helpers]:::done
    test_exit_code_helpers[Test Exit Code Helpers]:::done
    call_sites[Call Sites]:::done
    classDef done       fill:#166534,color:#bbf7d0
    classDef inprogress fill:#854d0e,color:#fef08a
    classDef planned    fill:#374151,color:#e5e7eb
    classDef amendment  fill:#1e3a5f,color:#bfdbfe
    classDef blocked    fill:#7f1d1d,color:#fecaca
```

## Nodes
| Node | Type | Status |
|:-----|:-----|:-------|
| `error_taxonomy_conversions.md` | 📄 Leaf Task | ✅ Done |
| `shared_topic_resolution.md` | 📄 Leaf Task | ✅ Done |
| `git_ops_shared_helpers.md` | 📄 Leaf Task | ✅ Done |
| `test_exit_code_helpers.md` | 📄 Leaf Task | ✅ Done |
| `call_sites/` | 📁 Directory | ✅ Done |

## Amendment Log
| ID | Date | Source | Nodes Added | Rationale |
|:---|:-----|:-------|:------------|:----------|

## Progress
| Node | Branch | Commits | Notes |
|:-----|:-------|:--------|:------|
| `error_taxonomy_conversions.md` | --- | 3 | branch claude/v092-error-taxonomy. Verified adversarially: merge as-is. Step-3 design claim CONFIRMED — impls alone changed no test. Verifier empirically proved .context() does not break downcast_ref (main.rs:154 walks the chain). |
| `shared_topic_resolution.md` | --- | 2 | branch claude/v092-shared-topic. Mechanical; merged on implementer report. Independently re-confirmed the corrected 8-site inventory and that repair.rs:188 is a different operation. |
| `git_ops_shared_helpers.md` | --- | 3 | branch claude/v092-git-ops-helpers. Verified adversarially: merge as-is. Live-index use confirmed PRE-EXISTING (both originals identical), not a regression. Tolerant path empirically still refuses on wrong branch. |
| `test_exit_code_helpers.md` | --- | 1 | coordinator-authored, no worktree branch. Found the two expect_refused copies had drifted; worklog_inplace's omitted exit_code(). Steps 1-2 bundled into one commit — deviation. |
