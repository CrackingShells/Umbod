# umbod release lifecycle

A release is a consequence of merging, not a ceremony. The `release` job in
`.github/workflows/ci.yml` runs on every push to `main` (and on
`workflow_dispatch`) after the gates and the commit-range check pass, and calls
`tools/release.py`. A second job, `publish`, then publishes the crate to
crates.io. Nothing is released by hand, from a laptop, ever; the single
exception is the one-time bootstrap publish at the end of this page.

## What CI does

`tools/release.py` executes, in order:

1. **Decide.** `git cliff --bumped-version` over the unit's paths — `skills/**`,
   `plugin.json`, `.claude-plugin/**`. No release-type commit in that window, or
   a tag that already exists, means **nothing to release**, and the run exits 0
   without touching the tree. This is what makes a re-run safe.
2. **Regenerate the changelog.** `git cliff --tag v<next> --output CHANGELOG.md`
   over the same paths.
3. **Move the version** in `skills/umbod/scripts/umbod/Cargo.toml`,
   `Cargo.lock`, `plugin.json` and `.claude-plugin/plugin.json`. All four, or a
   manifest would advertise a version the crate does not have — and a manifest
   whose version does not move tells Codex that nothing changed.
4. **Verify.** `tools/check_plugin.py --spec plugin.spec.json`, then that the
   three version files agree.
5. **Commit** `chore(release): <version> [skip ci]` — the marker stops the bump
   from triggering a run that would find nothing to release.
6. **Tag** `v<version>` (annotated) and **push** the commit and the tag.
7. **Publish** the GitHub Release with generated notes.

Guards run before any write: a dirty worktree refuses, and outside CI the local
branch must be `main` (in CI, `GITHUB_REF` must be `refs/heads/main`).

## What the publish job does

The crate `umbod` is published to crates.io with Trusted Publishing: GitHub
mints an OIDC token for the job, crates.io exchanges it for a short-lived
registry token, and the token is revoked when the job ends. No long-lived token
is stored in the repository. The `publish` job runs after `release`, in the
`crates-io` GitHub environment, and is the only job with `id-token: write`.

1. **Guard.** The job runs only on `main`, never for a pull request, and only
   when the repository variable `PUBLISH_CRATE` is `true`. Until the bootstrap
   below is finished the variable is unset and the job is skipped, which is not
   a failure.
2. **Read the version** from `skills/umbod/scripts/umbod/Cargo.toml` on `main`.
3. **Ask the index.** `tools/crate_published.py umbod <version>` exits 0 when
   crates.io lists the version (a yanked version counts), 1 when it does not,
   and 2 when the index could not be read. On 0 the job prints
   `umbod <version> already published` and stops; on 2 it fails and publishes
   nothing.
4. **Package and publish.** The job checks out the commit the release tagged
   (`v<version>`), not whatever `main` has become since, and builds the crate
   with `cargo package --locked` before any token exists, because compiling runs
   the dependencies' build scripts. Only then does it mint the token and run
   `cargo publish --locked --no-verify`, the one step that holds it.

`publish` runs after a run that cut a release and after a run that found nothing
to release, and the check in step 3 turns the second into a no-op. It does not
run when `gates`, `commits` or `release` failed. It sits outside `release` on
purpose: dispatching the workflow on `main` retries a failed publish without
cutting another release, and two publishes never overlap.

**The `crates-io` environment is the security boundary.** The `if` guard above
lives in a workflow file, and a branch can edit a workflow file, so a workflow
edited on another branch would skip the guard and ask crates.io for a token.
crates.io's Trusted Publisher match checks the repository, the workflow file
name and the environment, and carries no branch claim. What stops that branch is
the environment: its deployment branches are limited to `main`, so GitHub
refuses to run any job that names `crates-io` from another ref and the OIDC
token is never issued. Required reviewers on the environment are an optional
second lock. Without the branch restriction, anyone who can push a branch can
publish.

## Verifying a release

Verify artifacts, not the job log:

```bash
git pull --tags
git log -1 --format=%s                 # chore(release): <version> [skip ci]
git describe --tags --exact-match      # v<version>
gh release view v<version>             # the Release and its notes
```

Then check that the version agrees everywhere:

```bash
grep -m1 '^version' skills/umbod/scripts/umbod/Cargo.toml
python3 -c "import json; print(json.load(open('plugin.json'))['version'])"
python3 -c "import json; print(json.load(open('.claude-plugin/plugin.json'))['version'])"
```

All three print the same version, and it matches the tag. To prove a re-run is
harmless, dispatch the workflow again on `main`; the script must print
`nothing to release`, and the `publish` job must print `umbod <version> already
published`.

Then check the crate on the registry:

```bash
cargo info umbod                                  # the version crates.io lists
python3 tools/crate_published.py umbod <version>  # exit 0 once it is there
```

## Recovery

- **No release appeared after a release-type merge.** Check the run:
  `gh run list --branch main --limit 3`. If the job failed, read
  `gh run view <id> --log-failed`.
- **The job failed and a bump commit may exist.** Compare `origin/main` with the
  tag list. If the bump commit landed but the tag did not, run the workflow
  again with **workflow_dispatch**, not the "re-run" button: a re-run uses the
  original SHA, which is now behind `main`.
- **The bump push was rejected** because another push landed first: nothing was
  published for this run, and the next run releases both changes together.
- **A tag exists but its Release does not.** `gh release create v<version>
  --generate-notes` is the only manual step ever needed, and it is a repair, not
  a release.
- **The tag and the Release exist but the crate does not.** Dispatch the workflow
  on `main` (with `PUBLISH_CRATE` set): `release` finds nothing to release and
  `publish` publishes the version in `Cargo.toml`.
- **The `publish` job failed, and the index already lists the version.** Nothing
  to do: it was published. A re-run, or a dispatch, prints `already published`.
- **The `publish` job failed before the index lists the version.** Read
  `gh run view <id> --log-failed`, fix the cause and dispatch the workflow on
  `main`. A published version can never be published again, so a crate that
  needs a fix needs a new release.
- **A newer release was cut before the retry.** `publish` only ever publishes
  the version at the tip of `main`, the tagged commit. The version that failed
  stays unpublished on crates.io although its tag and its GitHub Release exist.
  That gap is accepted: versions are cheap, and the newer version carries the
  same changes.

## Why git-cliff, and when release-plz takes over

The crate and the plugin share one version and the one tag `v<version>`, and
that version must move when only skill prose changes. release-plz — the tool the
org's Rust repository uses — decides a package changed only from files under
that package's directory, and its knobs filter commit types or merge other
*packages*; they cannot widen the path. A plugin version that ignores skill
prose is a plugin Codex never reinstalls.

git-cliff is already the repository's machinery and expresses the scope exactly.
`tools/release.py` keeps the unit in a descriptor (`UNITS`) rather than in code,
so the split is a config change:

| Stage | Units | Tool | Tags |
|:--|:--|:--|:--|
| Now | the crate and the plugin, one version (skills plus manifests) | git-cliff + `tools/release.py`, then the `publish` job | `v<version>` |
| Crate and plugin versioned apart | the crate, and the plugin | release-plz for the crate (as Candler configures it), git-cliff for the plugin | `umbod-v<version>`, `v<version>` |

A change to skill prose alone therefore publishes a crate patch whose code is
identical to the previous one. That is accepted: versions are cheap, and the
plugin must move.

## Local commands

```bash
make release-dry     # print the next version, write nothing
```

That is the only local command. `tools/release.py` also accepts `--no-push` for
a maintainer rehearsal on `main`; it writes a commit and an annotated tag and
publishes nothing, so it cannot produce a release — but it must never be used to
"finish" one: push and publish belong to CI.

## One-time bootstrap

crates.io lets a Trusted Publisher be configured only for a crate that already
exists, so the maintainer publishes the first version by hand. Neither CI nor an
agent does this: the maintainer runs these steps, in this order, and sets
`PUBLISH_CRATE` last.

1. Sign in to crates.io and create an API token with the `publish-new` scope
   only, restricted to the crate pattern `umbod`, expiring in one day.
2. On the commit CI already tagged, run `cargo publish --dry-run --locked`; it
   needs no token. Then publish for real, passing the token for this one command
   and typing it yourself, never into a chat or a file:
   `CARGO_REGISTRY_TOKEN=<token> cargo publish --locked`. Both commands take
   `--manifest-path skills/umbod/scripts/umbod/Cargo.toml`. This publishes the
   version in `Cargo.toml`, which must be the version of the latest tag. Do not
   run `cargo login`: it leaves the token in `~/.cargo/credentials.toml`.
3. In the crate's settings on crates.io, add a Trusted Publisher: owner
   `CrackingShells`, repository `Umbod`, workflow `ci.yml`, environment
   `crates-io`.
4. Revoke the token from step 1.
5. On GitHub, create the environment `crates-io` (Settings, Environments) and
   limit its deployment branches to `main`. This is required, not a hardening
   extra: it is the only thing that keeps another branch from publishing (see
   the security boundary above). Required reviewers are optional.
6. Set the repository variable `PUBLISH_CRATE` to `true`.
7. Dispatch the workflow on `main` and read the `publish` job. If the tip of
   `main` is still the version you published by hand, it prints
   `umbod <version> already published`. If another release was cut in between,
   it publishes that newer version for real, which is the design working.

From then on every release publishes itself, and removing the variable (or
setting it to anything but `true`) switches publication off again.
