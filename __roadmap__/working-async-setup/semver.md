# A-3 Semver Automation

**Goal**: Adopt conventional-commit-driven semver via locked tooling (`git-cliff` + `cargo-release`) with a custom commit-type→bump policy so the `wkas` version stops being frozen at `0.1.0` and only advances on real product changes.
**Pre-conditions**:
- [ ] `wkas` source tree present at `skills/working-async/scripts/wkas/` with a Rust toolchain available
- [ ] `git-cliff` and `cargo-release` installed and on `PATH`
- [ ] Existing commit history already follows Conventional Commits (the input git-cliff consumes)
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ `git cliff --bumped-version` advances the version past `0.1.0` when run against `feat`/`fix` history [run]
- ⬜ A synthetic `feat:` commit yields a higher `git cliff --bumped-version` than the current tag, while synthetic `report:`/`rdm:`/`design:` commits yield no advance [run]
- ⬜ `cliff.toml` `commit_parsers` classify `feat`/`fix`/breaking as bumping and `report`/`rdm`/`design`/`chore`/`docs`/`style`/`test`/`refactor` as non-bumping [static]
- ⬜ The release procedure (git-cliff bump+changelog, then cargo-release set+tag) is documented under `scripts/wkas/docs/` [static]
**References**: [Approved plan §Track A · A-3](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — tooling LOCKED to `git-cliff` + `cargo-release` (NOT cargo-smart-release, NOT release-plz); the crate is unpublished (`publish = false`) so registry-diffing tools do not apply · [wkas Cargo.toml](../../skills/working-async/scripts/wkas/Cargo.toml) — `publish = false`, `version = "0.1.0"`

## Step 1: Configure git-cliff with the custom commit-type → bump policy

**Goal**: Add `cliff.toml` so git-cliff computes the next semver and renders the changelog under a repo-specific bump policy that excludes documentation-class commit types.

**Implementation Logic**:
Add `skills/working-async/scripts/wkas/cliff.toml` with a `[git]` `commit_parsers` list that encodes the locked policy. Bumping types: `feat` → minor, `fix` → patch, and any breaking-change marker (`!` suffix or `BREAKING CHANGE:` footer) → major. Non-bumping types — they may carry a `group` so they appear in the changelog, but each must set `bump = "false"`/be excluded from the bump computation so they never advance the version: the repo-specific `report` (commits touching `__reports__/`), `rdm` (`__roadmap__/`), `design` (`__canons__/`), plus the conventional housekeeping types `chore`, `docs`, `style`, `test`, `refactor`. Configure `[bump]` so git-cliff derives the next version from this parser table alone.

WHY: the binary is installed from a local tree and its version has been stuck at `0.1.0` across dozens of commits; a frozen version defeats provenance. But this repo commits heavy `report:`/`rdm:`/`design:` traffic that must NOT mint releases — only `feat`/`fix`/breaking are product-facing. Encoding that asymmetry in `commit_parsers` is what makes the version a meaningful signal rather than a commit counter. Tooling is locked here; later steps document and prove it.

**Deliverables**: `skills/working-async/scripts/wkas/cliff.toml` — `[git]` `commit_parsers` mapping `feat`→minor, `fix`→patch, breaking→major (bumping) and `report`/`rdm`/`design`/`chore`/`docs`/`style`/`test`/`refactor` as non-bumping; `[changelog]` template; `[bump]` config driving version derivation from the parser table
**Consistency Checks**: `cd skills/working-async/scripts/wkas && grep -Eq 'message = "\^report' cliff.toml && grep -Eq 'message = "\^rdm' cliff.toml && grep -Eq 'message = "\^design' cliff.toml` (expected: PASS)
**Commit**: `build(wkas-semver): lock git-cliff bump policy excluding report/rdm/design types`

## Step 2: Wire cargo-release to consume the git-cliff-computed version

**Goal**: Configure cargo-release so it performs the version set in `Cargo.toml` and creates the git tag, leaving bump computation and changelog rendering to git-cliff.

**Implementation Logic**:
Add a `[package.metadata.release]` block (or `release.toml`) to `skills/working-async/scripts/wkas/Cargo.toml` that delegates the version bump to git-cliff's `--bumped-version` and has cargo-release perform the `Cargo.toml` version set plus the annotated git tag. Disable any cargo-release behavior that would compute its own bump or publish to a registry (`publish = false` already holds). The division of labor is explicit: git-cliff decides the number and writes `CHANGELOG.md`; cargo-release applies the number to `Cargo.toml` and tags.

WHY: keeping a single source of truth for the bump (git-cliff's parser table from Step 1) prevents the two tools from disagreeing on the next version. cargo-release is reduced to the mechanical set+tag it does well, so the policy lives in exactly one place.

**Deliverables**: `skills/working-async/scripts/wkas/Cargo.toml` — `[package.metadata.release]` keys delegating bump to git-cliff and enabling version set + git tag, registry publish disabled
**Consistency Checks**: `cd skills/working-async/scripts/wkas && grep -q '\[package.metadata.release\]' Cargo.toml && cargo release --help >/dev/null 2>&1` (expected: PASS)
**Commit**: `build(wkas-semver): configure cargo-release to set version and tag from git-cliff`

## Step 3: Prove the bump policy with a synthetic-commit experiment

**Goal**: Demonstrate falsifiably that documentation-class commits do not bump while `feat` does, locking the policy against regression.

**Implementation Logic**:
Run a controlled experiment on a throwaable branch. Record the baseline `git cliff --bumped-version`. Make a synthetic `report:` commit (then `rdm:`, then `design:`) and confirm `git cliff --bumped-version` is unchanged versus baseline for each. Then make a synthetic `feat:` commit and confirm `git cliff --bumped-version` is strictly greater. Capture the three no-bump cases and the one bump case as the evidence the policy works; discard the throwaway commits afterward (no release artifacts are committed in this step).

WHY: a parser table is easy to get subtly wrong (a missing anchor, a mis-grouped type). Exercising it with real `report:`/`rdm:`/`design:` versus `feat:` commits is the only check that distinguishes "configured" from "correct," and it directly falsifies the central claim of this leaf.

**Deliverables**: `skills/working-async/scripts/wkas/docs/semver-policy.md` — recorded experiment: baseline version, the three non-bumping cases (`report`/`rdm`/`design`), and the one bumping case (`feat`), each with the observed `git cliff --bumped-version` output
**Consistency Checks**: `cd skills/working-async/scripts/wkas && base=$(git cliff --bumped-version) && git commit --allow-empty -q -m 'report: synthetic noop' && [ "$(git cliff --bumped-version)" = "$base" ] && git commit --allow-empty -q -m 'feat: synthetic feature' && [ "$(git cliff --bumped-version)" != "$base" ]; r=$?; git reset -q --hard HEAD~2; [ $r -eq 0 ]` (expected: PASS)
**Commit**: `test(wkas-semver): prove report/rdm/design do not bump while feat does`

## Step 4: Document the release procedure and cut the first real bump

**Goal**: Document the maintainer's release command sequence under `scripts/wkas/docs/` and run it once so the version advances past `0.1.0` with a generated changelog.

**Implementation Logic**:
Add a release runbook under `scripts/wkas/docs/` describing the locked sequence: run git-cliff to compute the bumped version and write/refresh `CHANGELOG.md`, then run cargo-release to set that version in `Cargo.toml` and create the annotated git tag. Execute the sequence once against the real history so `Cargo.toml` advances past `0.1.0` and `CHANGELOG.md` gains its first generated entry, demonstrating the version is now a live signal rather than a frozen literal.

WHY: an undocumented automation rots; the runbook plus a real run makes the gate falsifiable and lets future maintainers reproduce a release without re-deriving each tool's flags. This is the payoff step — it consumes the policy from Steps 1–3 and retires the frozen `0.1.0`.

**Deliverables**: `skills/working-async/scripts/wkas/docs/release.md` (release runbook: git-cliff bump+changelog, then cargo-release set+tag); `skills/working-async/scripts/wkas/CHANGELOG.md` (generated, first entry); `skills/working-async/scripts/wkas/Cargo.toml` (`version` advanced past `0.1.0`)
**Consistency Checks**: `cd skills/working-async/scripts/wkas && ! grep -Eq '^version = "0\.1\.0"' Cargo.toml && test -s CHANGELOG.md && test -f docs/release.md` (expected: PASS)
**Commit**: `docs(wkas-semver): document release runbook and cut the first automated version bump`
