# A-3 Semver Automation

**Goal**: Adopt conventional-commit-driven semver via locked tooling (`git-cliff` + plain `git tag`) with a crate-scoped, custom commit-type→bump policy so the `wkas` version stops being frozen at `0.1.0` and only advances on real product changes to the crate.
**Pre-conditions**:
- [ ] `wkas` source tree present at `skills/working-async/scripts/wkas/` with a Rust toolchain available
- [ ] `git-cliff` (2.x) installed and on `PATH`
- [ ] Existing commit history already follows Conventional Commits (the input git-cliff consumes)
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ `git cliff --bumped-version` (run crate-scoped) advances the version past `0.1.0` when run against `feat`/`fix` history touching the crate dir [run]
- ⬜ A real `feat:` commit touching a file inside `skills/working-async/scripts/wkas/` yields a higher `git cliff --bumped-version` than the current tag, while `report:`/`rdm:`/`design:` commits and a `feat:` commit touching a file outside the crate yield no advance [run]
- ⬜ `cliff.toml` `commit_parsers` classify `feat`/`fix`/breaking as bumping and `report`/`rdm`/`design`/`chore`/`docs`/`style`/`test`/`refactor` as non-bumping via `skip = true` [static]
- ⬜ `v0.1.0` tag points at commit `a327bcf` (the cargo-scaffold commit), not the repo's first commit [run]
- ⬜ The release procedure (git-cliff bump+changelog, then scripted `Cargo.toml` version edit + `git tag -a`) is documented under `scripts/wkas/docs/` [static]
**References**: [Approved plan §Track A · A-3](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — tooling LOCKED to `git-cliff` + plain `git tag` (NOT cargo-release, NOT cargo-smart-release, NOT release-plz); the crate is unpublished (`publish = false`) so registry-diffing tools do not apply · [wkas Cargo.toml](../../skills/working-async/scripts/wkas/Cargo.toml) — `publish = false`, `version = "0.1.0"`

## Step 1: Configure git-cliff with the crate-scoped custom commit-type→bump policy

**Goal**: Add `cliff.toml` so git-cliff, when run path-filtered to the crate directory, computes the next semver and renders the changelog under a bump policy that excludes documentation-class commit types.

**Implementation Logic**:
Add `skills/working-async/scripts/wkas/cliff.toml` with a `[git]` `commit_parsers` list encoding the locked policy. Bumping types: `feat` → minor, `fix` → patch, any breaking-change marker (`!` suffix or `BREAKING CHANGE:` footer) → major. Non-bumping types use `skip = true` so they are excluded from both the bump computation and the changelog: the repo-specific `report` (commits touching `__reports__/`), `rdm` (`__roadmap__/`), `design` (`__canons__/`), plus conventional housekeeping types `chore`, `docs`, `style`, `test`, `refactor`. Configure `[bump]` so git-cliff derives the next version from this parser table alone.

Critically: git-cliff MUST be invoked with crate-scoped path filtering — either by running it from inside `skills/working-async/scripts/wkas/` (so git-cliff auto-detects the crate boundary) or by passing `--include-path "skills/working-async/scripts/wkas/**"` explicitly. Do NOT run git-cliff in whole-repo mode (`--repository "$(git rev-parse --show-toplevel)"`). The binary's version must track commits to the crate, not `feat:` commits anywhere else in the monorepo.

WHY cargo-release is dropped: cargo-release adds a crates.io index network call and a `git commit -am` footgun with zero benefit for an unpublished (`publish = false`) single binary. The replacement — a scripted `sed`/`python` one-liner to set `version` in `Cargo.toml` plus `git tag -a v<NEXT>` — is simpler, auditable, and requires no extra dependency. WHY non-bumping types use `skip = true` rather than a `group` entry: git-cliff 2.13.1's `skip = true` drops those types from both the bump computation and the CHANGELOG (acceptable for internal types); a future git-cliff `no_increment_regex` could re-include them in the changelog without bumping if desired.

**Deliverables**: `skills/working-async/scripts/wkas/cliff.toml` — `[git]` `commit_parsers` mapping `feat`→minor, `fix`→patch, breaking→major (bumping) and `report`/`rdm`/`design`/`chore`/`docs`/`style`/`test`/`refactor` as non-bumping (`skip = true`); `[changelog]` template; `[bump]` config driving version derivation from the parser table
**Consistency Checks**: `cd /Users/hacker/Documents/explore/async_work_style/.claude/worktrees/distracted-panini-a5e253/skills/working-async/scripts/wkas && grep -Eq 'message = "\^report' cliff.toml && grep -Eq 'message = "\^rdm' cliff.toml && grep -Eq 'message = "\^design' cliff.toml && grep -q 'skip = true' cliff.toml` (expected: PASS)
**Commit**: `build(wkas-semver): lock git-cliff crate-scoped bump policy excluding report/rdm/design types`

## Step 2: Anchor v0.1.0 on the cargo-scaffold commit and document the release runbook

**Goal**: Place the `v0.1.0` tag at the commit that actually introduced the crate (`a327bcf`), and document the complete release procedure under `scripts/wkas/docs/` so future maintainers can reproduce a bump without re-deriving each tool's flags.

**Implementation Logic**:
Run `git tag -a v0.1.0 a327bcf -m "chore: anchor v0.1.0 on cargo scaffold commit"` to anchor the baseline at the commit whose subject is `feat(working-async): migrate cargo scaffold and state module from playbook` — the commit that actually introduced the crate, not the repo's first roadmap-doc commit. This baseline is what git-cliff uses as the lower bound when computing the next bump.

Then add `skills/working-async/scripts/wkas/docs/release.md` documenting the full locked release sequence: (1) `cd skills/working-async/scripts/wkas && git cliff --bumped-version --include-path "skills/working-async/scripts/wkas/**"` to compute `NEXT`; (2) `git cliff --output CHANGELOG.md --include-path "skills/working-async/scripts/wkas/**"` to regenerate the changelog; (3) a `sed` or `python` one-liner to set `version = "NEXT"` in `Cargo.toml`; (4) `git add CHANGELOG.md Cargo.toml && git commit -m "chore(wkas-semver): bump to vNEXT"`; (5) `git tag -a vNEXT -m "release: vNEXT"`. Document the rationale for each flag and why cargo-release is not used.

WHY anchor on `a327bcf` not the repo's first commit: the repo started with roadmap docs, not the binary; using the first commit inflates the commit window and would count non-crate commits in the bump even with path filtering, because git-cliff counts commits older than the tag as pre-history. The correct baseline is the commit that introduced the artifact being versioned.

**Deliverables**: git tag `v0.1.0` pointing at `a327bcf`; `skills/working-async/scripts/wkas/docs/release.md` — step-by-step release runbook (git-cliff bump+changelog with `--include-path`, scripted `Cargo.toml` version edit, `git tag -a`)
**Consistency Checks**: `git -C /Users/hacker/Documents/explore/async_work_style/.claude/worktrees/distracted-panini-a5e253 tag -l v0.1.0 | grep -q v0.1.0 && git -C /Users/hacker/Documents/explore/async_work_style/.claude/worktrees/distracted-panini-a5e253 rev-list -n1 v0.1.0 | grep -q a327bcf` (expected: PASS)
**Commit**: `docs(wkas-semver): anchor v0.1.0 on cargo-scaffold commit and document release runbook`

## Step 3: Prove the crate-scoped bump policy with real file-touching commits

**Goal**: Demonstrate falsifiably — using real commits touching files, not empty commits — that non-crate and documentation-class commits do not advance the crate-scoped bumped-version while a crate-touching `feat:` commit does.

**Implementation Logic**:
Run a controlled experiment on the working branch. Record the baseline with `git cliff --bumped-version --include-path "skills/working-async/scripts/wkas/**"`. Then:

(a) Make real commits touching files outside the crate: touch a file in `__reports__/` and commit with `report:`, touch a file in `__roadmap__/` and commit with `rdm:`, touch a file in `__canons__/` and commit with `design:`, and touch a file in a non-crate directory with a `feat:` message — assert that `git cliff --bumped-version --include-path "skills/working-async/scripts/wkas/**"` equals the baseline for each.

(b) Make a real commit touching a file inside `skills/working-async/scripts/wkas/` with a `feat:` message — assert that `git cliff --bumped-version --include-path "skills/working-async/scripts/wkas/**"` is strictly greater than the baseline.

(c) Clean up: reset the branch and restore the working tree to remove the synthetic commits and file changes.

WHY real files, not `--allow-empty`: empty commits are invisible to git-cliff's path filter — an empty commit with `feat:` would not advance the crate-scoped bump even though it has the right type, making the test tautological in one direction. Real file-touching commits correctly exercise both the type filter and the path filter together.

**Deliverables**: `skills/working-async/scripts/wkas/docs/semver-policy.md` — recorded experiment: baseline version, the four non-bumping cases (real commits: `report:`/`rdm:`/`design:` types and non-crate `feat:`), the one bumping case (crate-touching `feat:`), each with the observed `git cliff --bumped-version` output; explanation of why empty commits were rejected
**Consistency Checks**: `cd /Users/hacker/Documents/explore/async_work_style/.claude/worktrees/distracted-panini-a5e253 && start=$(git rev-parse HEAD) && base=$(git cliff --bumped-version --include-path "skills/working-async/scripts/wkas/**" 2>/dev/null) && touch __reports__/_synthetic_test.md && git add __reports__/_synthetic_test.md && git commit -q -m 'report: synthetic noop outside crate' && [ "$(git cliff --bumped-version --include-path "skills/working-async/scripts/wkas/**" 2>/dev/null)" = "$base" ] && touch skills/working-async/scripts/wkas/src/_synthetic_feat.rs && git add skills/working-async/scripts/wkas/src/_synthetic_feat.rs && git commit -q -m 'feat!: synthetic breaking crate-touching feature' && [ "$(git cliff --bumped-version --include-path "skills/working-async/scripts/wkas/**" 2>/dev/null)" != "$base" ]; r=$?; git reset -q --hard "$start"; git clean -qf __reports__/_synthetic_test.md skills/working-async/scripts/wkas/src/_synthetic_feat.rs 2>/dev/null; [ $r -eq 0 ]` (expected: PASS)
**Commit**: `test(wkas-semver): prove crate-scoped policy: non-crate feat and report/rdm/design do not bump`

## Step 4: Cut the first real bump past v0.1.0

**Goal**: Run the documented release sequence once against the real crate history so the version advances past `0.1.0` with a generated changelog, demonstrating the version is now a live signal rather than a frozen literal.

**Implementation Logic**:
Execute the release runbook from `docs/release.md` against the real history. With `v0.1.0` anchored on `a327bcf`, git-cliff scans commits between that tag and HEAD that touch the crate path — any `feat:` or `fix:` commits in `skills/working-async/scripts/wkas/` since the scaffold will determine the bump magnitude. Run `git cliff --bumped-version --include-path "skills/working-async/scripts/wkas/**"` to obtain `NEXT`; run `git cliff --output CHANGELOG.md --include-path "skills/working-async/scripts/wkas/**"` to write the changelog; apply the `sed`/`python` one-liner to set `version = "NEXT"` in `Cargo.toml`; commit both files; then run `git tag -a vNEXT -m "release: vNEXT"`. The result is `Cargo.toml` with a version past `0.1.0`, a `CHANGELOG.md` with its first generated entry, and a `vNEXT` annotated tag.

WHY this step is last: it consumes the policy from Step 1, the baseline tag from Step 2, and the proof from Step 3. Running it earlier would produce a version without a verified policy and without a correct baseline, making the version number meaningless.

**Deliverables**: `skills/working-async/scripts/wkas/CHANGELOG.md` (generated, first entry); `skills/working-async/scripts/wkas/Cargo.toml` (`version` advanced past `0.1.0`); annotated git tag `v<NEXT>` on the bump commit
**Consistency Checks**: `cd /Users/hacker/Documents/explore/async_work_style/.claude/worktrees/distracted-panini-a5e253/skills/working-async/scripts/wkas && ! grep -Eq '^version = "0\.1\.0"' Cargo.toml && test -s CHANGELOG.md && git -C /Users/hacker/Documents/explore/async_work_style/.claude/worktrees/distracted-panini-a5e253 tag -l 'v*' | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | grep -v '^v0\.1\.0$' | grep -q '.'` (expected: PASS)
**Commit**: `feat(wkas-semver): cut first automated version bump past v0.1.0 with generated changelog`
