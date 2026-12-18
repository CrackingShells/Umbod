# CI trusted publish

**Goal**: Every release is published to crates.io from CI through Trusted Publishing, idempotently and only when the PI has switched it on, and a packaging break fails the pull request.
**Pre-conditions**:
- [ ] `install_docs` merged and sanctioned by the PI in chat
- [ ] `make package` exists and passes on the integration branch
- [ ] Network access to `https://index.crates.io` and to `api.github.com` (for pinning action SHAs with `gh api`)
**Success Gates**:
- ⬜ `python3 tools/crate_published.py serde 1.0.0` exits 0, `python3 tools/crate_published.py umbod 99.0.0` exits 1, and `python3 tools/crate_published.py` with no arguments exits 2 [run]
- ⬜ A `python3` check over `.github/workflows/ci.yml` shows: top-level `permissions` equals `{'contents': 'read'}`; `id-token` is `write` on `publish` and on no other job; `publish` has `needs` containing `release`, `environment` equal to `crates-io`, and an `if` containing `github.ref == 'refs/heads/main'`, `github.event_name != 'pull_request'` and `vars.PUBLISH_CRATE == 'true'`; every `uses:` is pinned to a 40-character SHA [static]
- ⬜ `actionlint .github/workflows/ci.yml` exits 0 when `actionlint` is installed; otherwise the same YAML check is the evidence [run]
- ⬜ The `gates` job runs `cargo package --locked --manifest-path skills/umbod/scripts/umbod/Cargo.toml` after the tests [static]
- ⬜ `skills/umbod/scripts/umbod/docs/release.md` and the root README `Releases` section describe the crate publication, the idempotent re-run, the `PUBLISH_CRATE` switch and the bootstrap, and `python3 tools/release.py --dry-run` still prints `nothing to release` or a `next vX.Y.Z` line [run]
**References**: [R01 §D](~/.claude/plans/i-have-kept-umbod-delightful-platypus.md) — job shape; [R03 ci.yml](../../../../.github/workflows/ci.yml) — `gates` and `release`; [R02 release.md](../../../../skills/umbod/scripts/umbod/docs/release.md) — the lifecycle text to extend

## Step 1: Gate the package on every pull request
**Goal**: A crate that cannot package fails the pull request, not the release.
**Implementation Logic**:
In `.github/workflows/ci.yml`, in the `gates` job after `Test the crate`, add a step `Package the crate` running `cargo package --locked --manifest-path skills/umbod/scripts/umbod/Cargo.toml`. It reuses the job's toolchain and cache, so it costs one more build from the unpacked tarball. Do not add `--allow-dirty`.
**Deliverables**: `.github/workflows/ci.yml` — step `Package the crate` in job `gates`
**Consistency Checks**: `python3 -c "import yaml; w=yaml.safe_load(open('.github/workflows/ci.yml')); s=[x.get('name') for x in w['jobs']['gates']['steps']]; assert 'Package the crate' in s"` (expected: PASS)
**Commit**: `ci(release): package the crate on every pull request`

## Step 2: Detect an already published version
**Goal**: A re-run, a dispatch and a push that released nothing cost nothing.
**Implementation Logic**:
`tools/crate_published.py <crate> <version>`: standard library only (`urllib.request`). It computes the sparse-index path (`1/<n>`, `2/<n>`, `3/<c>/<n>`, otherwise `<first two>/<next two>/<n>`, lowercase), GETs `https://index.crates.io/<path>` with `User-Agent: umbod-release-tooling`, a 10 second timeout and three attempts with a short back-off, and exits 0 when a line with `"vers": "<version>"` exists, 1 when the crate or the version is absent (HTTP 404, or no matching line), and 2 on any other failure or a wrong argument count, printing a one-line reason on stderr. A network failure is never exit 1: it must not be read as "not published" and trigger a publish. Functions: `index_path`, `is_published`, `main`. A yanked version still counts as published (crates.io forbids republishing it).
**Deliverables**: `tools/crate_published.py` — `index_path`, `is_published`, `main`
**Consistency Checks**: `python3 tools/crate_published.py serde 1.0.0; test $? -eq 0` (expected: PASS); `python3 tools/crate_published.py umbod 99.0.0; test $? -eq 1` (expected: PASS); `python3 tools/crate_published.py; test $? -eq 2` (expected: PASS); `python3 -c "import sys; sys.path.insert(0,'tools'); import crate_published as c; assert c.index_path('serde')=='se/rd/serde' and c.index_path('log')=='3/l/log' and c.index_path('cc')=='2/cc' and c.index_path('a')=='1/a'"` (expected: PASS)
**Commit**: `ci(release): detect an already published crate version`

## Step 3: Add the publish job
**Goal**: Publish the version in `Cargo.toml` with a short-lived token minted by Trusted Publishing, and nothing else.
**Implementation Logic**:
Add a job `publish` to `.github/workflows/ci.yml`: `needs: [release]`; `if` equal to `github.ref == 'refs/heads/main' && github.event_name != 'pull_request' && vars.PUBLISH_CRATE == 'true'` in a `${{ }}` expression; `runs-on: ubuntu-latest`; `timeout-minutes: 20`; `environment: crates-io`; `permissions: { contents: read, id-token: write }`. Steps: check out `ref: main` with `persist-credentials: false` (the release job's bump commit is the tip, and on a push that released nothing the tip is the pushed commit); install the toolchain with the same pinned action and ref as `gates`; read the version with `python3 -c "import tomllib; print(tomllib.load(open('skills/umbod/scripts/umbod/Cargo.toml','rb'))['package']['version'])"`; run `python3 tools/crate_published.py umbod "$VERSION"` and branch on its exit status (0: print `umbod $VERSION already published` and stop; 1: continue; anything else: fail the job); mint the token with `rust-lang/crates-io-auth-action` pinned to a full SHA (look the SHA up with `gh api repos/rust-lang/crates-io-auth-action/git/ref/tags/<tag>` and keep the tag in a trailing comment, as the other actions do); run `cargo publish --locked --manifest-path skills/umbod/scripts/umbod/Cargo.toml` with the token in `CARGO_REGISTRY_TOKEN` taken from the step output only. The workflow-level `permissions` stays `contents: read`. The job sits outside `release` on purpose, so `workflow_dispatch` retries a failed publish without re-cutting the release. Read the action's documented inputs and outputs from its README before writing the step.
**Deliverables**: `.github/workflows/ci.yml` — job `publish`; every `uses:` in it pinned
**Consistency Checks**: the Success Gate `python3` YAML check (expected: PASS); `actionlint .github/workflows/ci.yml` when installed (expected: PASS)
**Commit**: `ci(release): publish the crate with trusted publishing`

## Step 4: Document the publication and the bootstrap
**Goal**: The release lifecycle, the recovery paths and the one-time bootstrap live in the repository, not in a chat.
**Implementation Logic**:
In `skills/umbod/scripts/umbod/docs/release.md`: extend `What CI does` with the `publish` job and its guard; add a verification line for `cargo info umbod` or the index; add recovery entries (tag and Release exist but the crate does not: dispatch the workflow on `main`; the publish job fails after the index shows the version: nothing to do, it was published); rewrite the `Why git-cliff, and when release-plz takes over` table so its `Now` row says the crate ships with the plugin under one version and the one tag `v<version>`, and note that a skill-prose-only change publishes a code-identical crate patch (accepted: versions are cheap and the plugin must move); add a `One-time bootstrap` section holding the PI's steps in order: crates.io account and a short-lived `publish-new` token, `cargo login`, `cargo publish --dry-run --locked` then `cargo publish --locked` of the version CI already tagged, add the Trusted Publisher (`CrackingShells` / `Umbod`, workflow `ci.yml`, environment `crates-io`), revoke the token, create the `crates-io` environment on GitHub, set the repository variable `PUBLISH_CRATE` to `true`, dispatch the workflow on `main` and read `already published`. In the root `README.md` rewrite only the `Releases` section (CI also publishes the crate; nothing is released from a laptop except the one bootstrap publish). Fix the module docstring of `tools/release.py` that speaks of the CLI being published as a crate in the future.
**Deliverables**: `skills/umbod/scripts/umbod/docs/release.md` — `One-time bootstrap`, updated lifecycle, recovery and table; `README.md` — section `Releases`; `tools/release.py` — module docstring
**Consistency Checks**: `grep -q 'PUBLISH_CRATE' skills/umbod/scripts/umbod/docs/release.md && grep -q 'One-time bootstrap' skills/umbod/scripts/umbod/docs/release.md && grep -q 'crates.io' README.md` (expected: PASS); `python3 tools/release.py --dry-run` (expected: PASS)
**Commit**: `docs(release): document the crate publication and its bootstrap`
