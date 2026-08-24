# umbod Release Runbook

This document describes the complete, locked release procedure for the `umbod` binary.
Tooling is `git-cliff` + plain `git tag`. `cargo-release` is intentionally not used
(see rationale below).

## When and where to run

Version bumps are **manual** and **decoupled from merging**. No git hook or CI runs
this runbook — nothing fires on merge to `main`. Merges to `main` simply accumulate
unreleased commits; you cut a release only when you choose to, by running this runbook
yourself. (If you ever want bump-on-merge, that is a deliberate future addition — a CI
workflow running git-cliff on push to `main` — not wired up today.)

Run the release **on `main`, after merging the feature work**, so the bump commit, the
`CHANGELOG.md` entry, and the `v*` tag land on the canonical branch's history:

```sh
# 1. Merge your feature branch into main.
git checkout main && git merge --no-ff <feature-branch>

# 2. On main, run the Release steps below (compute version → changelog → bump → commit → tag).

# 3. Reinstall the binary from the CANONICAL checkout so `umbod` on PATH is fresh.
cargo install --path skills/umbod/scripts/umbod --force

# 4. If the umbod-setup skill is symlink-installed, re-point it at the canonical checkout.
ln -sfn "$PWD/skills/umbod-setup" ~/.claude/skills/umbod-setup
```

Steps 3–4 matter because the binary embeds the path of the tree it was built from
(for `umbod doctor`'s staleness check). Installing or symlinking from a temporary git
worktree leaves `umbod doctor` reporting STALE/UNKNOWN once that worktree is removed —
always deploy from the canonical checkout.

## Prerequisites

- `git-cliff` 2.x installed and on `PATH`
- Working copy on the campaign working branch (`main` or configured `umbod.pi.branch`)
- All leaf tasks for the release merged

## Release steps

All commands are run from **inside the crate directory** so git-cliff auto-detects the
`cliff.toml`. Path scoping is applied by the explicit `--include-path "skills/umbod/**"`
flag on each command (repo-root-relative), which counts the whole skill — crate source
plus skill docs.

```sh
cd skills/umbod/scripts/umbod
```

### 1. Compute the next version

```sh
NEXT=$(git cliff --bumped-version --include-path "skills/umbod/**")
echo "Next version: $NEXT"
```

`--bumped-version` consults the `cliff.toml` `commit_parsers` and `[bump]` config to
derive the correct SemVer increment from commits since the last `v*` tag that touch
the skill path.  `--include-path` scopes the commit window to the umbod skill (crate
source plus skill docs), so `feat:` commits elsewhere in the monorepo do NOT advance
the version.

If there are no bumping commits since the last tag, `git cliff --bumped-version` exits
non-zero and prints nothing — do not release in that case.

### 2. Regenerate the changelog

```sh
git cliff --tag "$NEXT" --output CHANGELOG.md --include-path "skills/umbod/**"
```

This overwrites `CHANGELOG.md` with the full history since `v0.1.0`, grouped by
release. Run from the crate root so `cliff.toml` is picked up automatically.

Pass `--tag "$NEXT"` so the new section is labeled `## [<version>]` rather than
`## [unreleased]` — the `v<NEXT>` tag does not exist yet at this point (it is created
in step 6), so without `--tag` git-cliff cannot know the pending version and labels
the section "unreleased".

### 3. Bump the version in Cargo.toml

```sh
python3 -c "
import re, pathlib
p = pathlib.Path('Cargo.toml')
t = p.read_text()
t = re.sub(r'^version = \"[^\"]+\"', f'version = \"{NEXT.lstrip(\"v\")}\"', t, count=1, flags=re.MULTILINE)
p.write_text(t)
"
```

Or with `sed` (macOS/BSD compatible):

```sh
sed -i '' "s/^version = \"[^\"]*\"/version = \"${NEXT#v}\"/" Cargo.toml
```

Verify the edit:

```sh
grep '^version' Cargo.toml
```

### 4. Prove the CLI doc is a real capture

```sh
cargo build --release
cargo run --example regen_docs -- --check
```

`docs/cli.md`'s `**Examples**:` blocks are generated, not hand-typed — the
`regen_docs` example drives the just-bumped tree's own compiled binary against a
throwaway sandbox repo and diffs the result against what is committed (see that
file's module header for the determinism contract and the exact normalization
rules). The `cargo build --release` first is not optional: `regen_docs` runs
`target/release/umbod` as-is and does not detect a stale binary, so without a
fresh build the gate would silently check the doc against a *previous* build's
output — a false verdict either way. Building first makes the captured binary the
one this release actually ships. Running it here, right after the version bump and right before the bump
commit, is what makes "the doc matches this release" a checked fact instead of a
hope: a doc that drifted since the last edit fails loudly, with a diff, instead of
silently riding along into the tagged commit. This gate exists precisely because
the doc used to drift — hand-maintained examples carried a retired output glyph
and a missing render-canon gutter that no reviewer caught before this generator
did. On failure, run `cargo run --example regen_docs -- --write`, review the diff
(it touches only `**Examples**:` blocks — see the file header), and stage the
result into the bump commit below.

### 5. Commit the changelog and version bump

```sh
git add CHANGELOG.md Cargo.toml Cargo.lock docs/cli.md
git commit -m "chore(umbod-semver): bump to $NEXT"
```

`Cargo.lock` is **not** optional here: it records the crate's own version, so the
next `cargo build` rewrites it whether or not you staged it. Omit it and the
release build stamps `umbod --version` with a `dirty` suffix from a tree that is
only dirty because of the bump you just made — and `umbod doctor`'s staleness
check reads that same stamp. The `v0.8.0` bump commit staged all three files;
this line previously named only two, which is how a `dirty` v0.8.1 build was
produced and then had to be amended. `docs/cli.md` joins the staged set for the
same reason `Cargo.lock` does: step 4 may have rewritten it, and leaving a
regenerated-but-uncommitted doc out of the bump commit is exactly the kind of gap
step 4 exists to close.

### 6. Tag the release commit

```sh
git tag -a "$NEXT" -m "release: $NEXT"
```

The tag must be annotated (`-a`) so `git cliff` finds it correctly as a release
boundary in future runs.

### 7. Verify the build

```sh
cargo build 2>&1 | tail -5
```

Confirm the binary compiles at the new version before pushing.

---

## Rationale: why not cargo-release?

`cargo-release` adds a crates.io network call (`cargo publish` dry-run) and a
`git commit -am` footgun that stages all tracked files, both with zero benefit for a
crate marked `publish = false`.  The replacement — a one-liner `sed`/`python` to set
`version` in `Cargo.toml` plus `git tag -a v<NEXT>` — is simpler, auditable, and
requires no extra tooling dependency.

## Rationale: why `--include-path`?

The repository is a monorepo. Without `--include-path`, git-cliff counts every
`feat:` commit across the entire repo history, which inflates the version and
breaks the principle that the version tracks umbod-skill-touching changes only.
The filter is `skills/umbod/**` — the crate source plus the skill docs
(`SKILL.md`, `references/**`), since the prose is the agent-facing contract and a
doc `refactor` is as user-relevant as a crate one (see `semver-policy.md`,
amendment 2026-07-04).

## Baseline tag: v0.1.0

The `v0.1.0` tag is anchored on commit `a327bcf`
(`feat(umbod): migrate cargo scaffold and state module from playbook`) — the
commit that introduced the crate.  The repo started with roadmap documentation commits;
using the repo's first commit as the baseline would inflate the commit window and make
pre-crate history count toward the version.
