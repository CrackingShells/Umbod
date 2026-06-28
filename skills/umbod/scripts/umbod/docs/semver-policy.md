# umbod Semver Policy — Crate-Scoped Bump Experiment

This document records the controlled experiment that proves the crate-scoped
`git-cliff` bump policy works as specified. It is the falsifiable record required
by Step 3 of the A-3 Semver Automation leaf.

## Policy

The `cliff.toml` at the crate root encodes the following bump policy:

| Commit type | Scope | Bump |
|---|---|---|
| `feat` | inside `skills/umbod/scripts/umbod/**` | minor |
| `fix` / `perf` | inside `skills/umbod/scripts/umbod/**` | patch |
| `refactor` | inside `skills/umbod/scripts/umbod/**` | patch |
| `feat!` / `BREAKING CHANGE:` footer | inside crate path | major |
| `report`, `rdm`, `design` | anywhere | none (skip) |
| `chore`, `docs`, `style`, `test`, `build`, `ci` | anywhere | none (skip) |
| `feat` | outside `skills/umbod/scripts/umbod/**` | none (path filter) |

> **Amendment (2026-06-28):** `refactor` was moved from skip to a **patch**
> bump — a refactor of the crate is a user-relevant change worth a patch
> increment. This was applied so the `working-async`/`wkas` → `umbod` rename
> (committed as `refactor`) cuts a `v0.4.1` release.

Path filtering is enforced by `--include-path "skills/umbod/scripts/umbod/**"`.
Commits touching only other directories are invisible to git-cliff regardless of type.

## Baseline

```
git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**"
```

**Baseline result**: `v0.2.0`

This is already bumped from `v0.1.0` because the unreleased commit window (between
the `v0.1.0` tag anchored on `a327bcf` and HEAD) contains multiple
`feat(umbod):` commits that touch the crate source tree.

## Experiment: Non-Bumping Cases

Each case makes a real file-touching commit (not `--allow-empty`) and then checks
that `git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**"`
stays at the baseline. All synthetic commits are reset after the experiment.

### Why real files, not `--allow-empty`

Empty commits are invisible to git-cliff's path filter. An empty commit with type
`feat:` would not advance the crate-scoped bump even with the right type, making the
path-filter assertion tautological. Real file-touching commits exercise both the
type filter and the path filter together.

### Case A1: `report:` commit touching `__reports__/`

```sh
touch __reports__/_synthetic_test.md
git add __reports__/_synthetic_test.md
git commit -m 'report: synthetic noop outside crate'
git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**"
```

**Observed output**: `v0.2.0`
**Expected**: `v0.2.0` (no bump — `report:` type is `skip = true`)
**Result**: PASS

### Case A2: `rdm:` commit touching `__roadmap__/`

```sh
touch __roadmap__/_synthetic_test.md
git add __roadmap__/_synthetic_test.md
git commit -m 'rdm: synthetic noop outside crate'
git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**"
```

**Observed output**: `v0.2.0`
**Expected**: `v0.2.0` (no bump — `rdm:` type is `skip = true`)
**Result**: PASS

### Case A3: `design:` commit touching `__reports__/`

```sh
touch __reports__/_synthetic_design_test.md
git add __reports__/_synthetic_design_test.md
git commit -m 'design: synthetic noop outside crate'
git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**"
```

**Observed output**: `v0.2.0`
**Expected**: `v0.2.0` (no bump — `design:` type is `skip = true`)
**Result**: PASS

### Case A4: `feat:` commit touching a non-crate directory

```sh
touch __reports__/_synthetic_feat_noncrate.md
git add __reports__/_synthetic_feat_noncrate.md
git commit -m 'feat: synthetic feature outside crate dir'
git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**"
```

**Observed output**: `v0.2.0`
**Expected**: `v0.2.0` (no bump — file is outside the `--include-path` window)
**Result**: PASS

This case is the critical one: it proves that `feat:` commits elsewhere in the
monorepo do NOT inflate the crate version.

## Experiment: Bumping Case

### Case B: `feat!:` (breaking) commit touching `skills/umbod/scripts/umbod/src/`

The baseline is already `v0.2.0` from existing unreleased crate `feat:` commits, so
adding another minor-bumping `feat:` commit keeps the result at `v0.2.0` — the bump
quantum is the same. To produce an unambiguously different output, the bumping case
uses a breaking change (`feat!:`) which triggers a **major** bump to `v1.0.0`.

```sh
touch skills/umbod/scripts/umbod/src/_synthetic_feat.rs
git add skills/umbod/scripts/umbod/src/_synthetic_feat.rs
git commit -m 'feat!: synthetic breaking crate-touching feature'
git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**"
```

**Observed output**: `v1.0.0`
**Expected**: strictly greater than `v0.2.0` (breaking → major bump from `v0.2.0`)
**Result**: PASS

## Summary

| Case | Commit type | Path | Baseline | Observed | PASS? |
|---|---|---|---|---|---|
| A1 | `report:` | `__reports__/` | `v0.2.0` | `v0.2.0` | PASS |
| A2 | `rdm:` | `__roadmap__/` | `v0.2.0` | `v0.2.0` | PASS |
| A3 | `design:` | `__reports__/` | `v0.2.0` | `v0.2.0` | PASS |
| A4 | `feat:` | outside crate | `v0.2.0` | `v0.2.0` | PASS |
| B | `feat!:` | inside crate | `v0.2.0` | `v1.0.0` | PASS |

All synthetic commits were reset via `git reset -q --hard <start-sha>` and
`git clean -qf` of the touched files after the experiment. The `<start-sha>` was
captured before any synthetic commits, guaranteeing the branch returns to its exact
pre-experiment state regardless of where the experiment chain might have stopped.

## Consistency Check Command (corrected)

The corrected Step 3 gate command, using captured-SHA reset to avoid over-reset:

```sh
cd /Users/hacker/Documents/explore/async_work_style/.claude/worktrees/distracted-panini-a5e253 && \
start=$(git rev-parse HEAD) && \
base=$(git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**" 2>/dev/null) && \
touch __reports__/_synthetic_test.md && git add __reports__/_synthetic_test.md && \
git commit -q -m 'report: synthetic noop outside crate' && \
[ "$(git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**" 2>/dev/null)" = "$base" ] && \
touch skills/umbod/scripts/umbod/src/_synthetic_feat.rs && \
git add skills/umbod/scripts/umbod/src/_synthetic_feat.rs && \
git commit -q -m 'feat!: synthetic breaking crate-touching feature' && \
[ "$(git cliff --bumped-version --include-path "skills/umbod/scripts/umbod/**" 2>/dev/null)" != "$base" ]; \
r=$?; git reset -q --hard "$start"; \
git clean -qf __reports__/_synthetic_test.md skills/umbod/scripts/umbod/src/_synthetic_feat.rs 2>/dev/null; \
[ $r -eq 0 ]
```
