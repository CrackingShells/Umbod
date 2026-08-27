# Error Taxonomy Conversions

**Goal**: Add three exhaustive `From<_> for UmbodError` impls in `src/ux/error.rs` so the crate has one error-mapping seam instead of four competing idioms.
**Pre-conditions**:
- [ ] Baseline `cargo test --no-fail-fast` green (1284 passed) on the branch point
- [ ] `src/ux/error.rs` still imports only `thiserror` (confirm before adding imports)
**Success Gates**:
- ⬜ `cargo test --lib ux::error` passes with unit tests covering every variant of all three source enums
- ⬜ `cargo test --no-fail-fast` still reports zero `test result: FAILED` with the impls present and ZERO call sites edited
- ⬜ `src/state.rs`, `src/topics.rs` and `src/validate.rs` remain free of any `crate::ux::error` import
- ⬜ Each new `match` carries a `// EXHAUSTIVE:` annotation per crate convention
**References**: [R01 §Location Map](../../__reports__/umbod-cli/04-untyped_error_exit_codes_observation_v0.md) — the systemic `TopicsError` gap and the 5 `parse_status` sites these impls will serve

## Step 1: Add exhaustive `From<StatusError> for UmbodError`
**Goal**: Give `StatusError` one total, exhaustive mapping into the exit-code taxonomy.
**Implementation Logic**:
`StatusError` (`src/state.rs:275`) has five variants: `Io{path,source}`, `MissingFrontmatter{path}`,
`UnterminatedFrontmatter{path}`, `Yaml{path,source}`, `Schema{path,message}`. Map them exhaustively:
an `Io` whose `source.kind() == ErrorKind::NotFound` is `UmbodError::NotFound` (the named topic does
not exist); any other `Io` kind is `UmbodError::IoError`; all four malformed-file variants are
`UmbodError::SchemaInvalid`.
WHY the malformed-file variants are `SchemaInvalid` and not `Internal`: this deliberately completes
what `f690266` left partial. That commit mapped only `Io`+`NotFound` and let malformed frontmatter
fall through to exit 15, with the result that a corrupted `QUESTIONS.md` exits 2 today while a
corrupted `STATUS.md` exits 15. `UmbodError::SchemaInvalid`'s own doc comment
(`src/ux/error.rs:35`) reads "STATUS / INTENT / HANDOFF frontmatter failed schema validation" — this
variant was defined for exactly this case.
Place the impl in `src/ux/error.rs`, NOT in `src/state.rs`. `state.rs` imports zero `crate::ux::error`
and zero `anyhow`; it is a deliberately UX-agnostic domain layer. `ux/error.rs` imports only
`thiserror`, so adding `use crate::state::StatusError;` there points the dependency downward and
creates no cycle.
Preserve the existing message wording where `f690266` pinned it: the NotFound arm must still name the
path, because tests assert on it.
**Deliverables**: `src/ux/error.rs` — `impl From<StatusError> for UmbodError` with a `// EXHAUSTIVE:` annotated match; a new `#[cfg(test)] mod tests` containing `status_io_notfound_maps_to_notfound`, `status_io_other_maps_to_ioerror`, `status_malformed_variants_map_to_schema_invalid`
**Consistency Checks**: `cargo test --lib ux::error` (expected: PASS)
**Commit**: `refactor(ux): add exhaustive From<StatusError> for UmbodError`

## Step 2: Add delegating `From<TopicsError>` and `From<ValidateError>`
**Goal**: Cover the two wrapper error enums by delegating to Step 1 rather than restating its logic.
**Implementation Logic**:
`TopicsError` (`src/topics.rs:119`) has `Io{path,source}`, `ThreadsRootMissing{project_root}` and
`StatusParse(#[from] StatusError)`. Map `ThreadsRootMissing` to `UmbodError::NotFound`, `Io` to
`UmbodError::IoError`, and `StatusParse(e)` by delegating: `e.into()`. The delegation is the point —
`TopicsError` already wraps `StatusError` via `#[from]`, so restating the five-variant match here
would create exactly the drift this campaign exists to remove.
`ValidateError` (`src/validate.rs:774`) similarly carries `Enumerate(#[from] TopicsError)`; delegate
that arm to the `TopicsError` impl and map its remaining variants by the same rules. Read the actual
variant list before writing the match — do not assume it is only `Enumerate` plus `Io`.
Both impls live in `src/ux/error.rs` alongside Step 1's, for the same layering reason.
This closes the systemic gap R01 records: all 14 `enumerate_topics` callers currently discard the
typed error, so `umbod status` returns `E_INTERNAL` where `E_IO` is documented. This step only makes
the conversion available; the call sites adopt it at depth 1.
**Deliverables**: `src/ux/error.rs` — `impl From<TopicsError> for UmbodError` and `impl From<ValidateError> for UmbodError`, both `// EXHAUSTIVE:` annotated, `StatusParse`/`Enumerate` arms delegating via `.into()`; unit tests `topics_threads_root_missing_maps_to_notfound`, `topics_status_parse_delegates_to_status_mapping`, `validate_enumerate_delegates_to_topics_mapping`
**Consistency Checks**: `cargo test --lib ux::error` (expected: PASS)
**Commit**: `refactor(ux): add delegating From<TopicsError> and From<ValidateError>`

## Step 3: Prove the impls alone change no existing exit code
**Goal**: Confirm the seam is inert until call sites opt in, which is what makes depth 1 safe to parallelise.
**Implementation Logic**:
Run the full suite with all three impls present and ZERO call sites edited. It must be green and
unchanged from the 1284-passing baseline.
WHY this is a real check and not ceremony: it discriminates a load-bearing design claim. These
handlers return `anyhow::Result<T>`, so `?` on a `Result<_, StatusError>` resolves
`From<StatusError> for anyhow::Error` through anyhow's blanket impl and never consults
`From<StatusError> for UmbodError`. If that claim is wrong, adding these impls would silently
re-route existing errors and some test would shift — so a green suite here is the evidence, and a
changed suite is a finding to report immediately rather than work around.
If any test does change, STOP and report it as a spec defect. Do not adjust the test to match.
**Deliverables**: none (verification only); record the observed pass count in the leaf's Progress note
**Consistency Checks**: `cargo test --no-fail-fast` (expected: PASS)
**Commit**: `test(ux): confirm From impls leave every existing exit code unchanged`
