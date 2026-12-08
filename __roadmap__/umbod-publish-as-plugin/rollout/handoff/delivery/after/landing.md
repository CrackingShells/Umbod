# Landing

**Goal**: The campaign lands on `main` through one gated pull request, and the first CI release is a verified fact.
**Pre-conditions**:
- [ ] `local_verification` recorded on the milestone branch with every machine-checkable gate green
- [ ] `remote_bootstrap` done: `origin` exists, `main` pushed, settings read back
- [ ] The active `gh` account can push and open pull requests in `CrackingShells/Umbod`
**Success Gates**:
- ✅ A pull request titled `merge(plugin): publish umbod to the CrackingShells marketplace` was merged with a merge commit, not a squash or a rebase
- ✅ `gh pr checks <pr>` was green on the merged head before merging
- ✅ `origin/main` carries the merge commit followed by `chore(release): 0.13.0 [skip ci]`
- ✅ Tag `v0.13.0` is annotated, points at the bump commit, and has a GitHub Release
- ✅ A second `workflow_dispatch` run reports nothing to release
**References**: [R01 §"Landing"](~/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md) — lane choice and the self-merge fallback

## Step 1: Push the milestone branch and open the pull request
**Goal**: Put the campaign in front of the gates once, with a title and body that will read correctly in `git log`.
**Implementation Logic**:
Push `milestone/umbod-publish-as-plugin`. Draft the title and body in files outside the working tree (so nothing is committed by accident): title `merge(plugin): publish umbod to the CrackingShells marketplace`; body leads with why (local-only repository, manual releases, no installable artifact), then what lands (remote plus CI release pipeline, plugin packaging for three ecosystems, hub mode bound to Nest, docs), then the verification evidence from `local_verification` with the commands run, then follow-ups (`cargo fmt`/clippy, the staleness hook, release-plz at extraction). Open it with `gh pr create --base main --head milestone/umbod-publish-as-plugin --title "$(cat <draft>/title.txt)" --body-file <draft>/body.md` and record the URL.
**Deliverables**: the pull request; this leaf's record of its URL and of the draft file paths
**Consistency Checks**: `gh pr view --json title --jq .title | grep -qx 'merge(plugin): publish umbod to the CrackingShells marketplace'` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): record the campaign pull request`

## Step 2: Watch the gates and fix what they catch
**Goal**: Merge only a head that passed the gates, with every failure diagnosed from its own log.
**Implementation Logic**:
Watch with the `waiting-on-processes` skill rather than an ad-hoc loop: run `gh pr checks <pr> --interval 30 --watch` as a background task (it ends by itself and exits non-zero when a check fails), then read a failed job with `gh run view <id> --log-failed`. The first run is also the first proof that the crate's tests pass on `ubuntu-latest`; if a test proves macOS-only, move the `gates` job to `macos-latest` and say so in the PR body rather than weakening the check. Every fix is a typed commit pushed to the milestone branch, which restarts the watch. A failing title check is fixed by editing the title, which re-runs only that workflow. Record the green run's URL and the head SHA.
**Deliverables**: this leaf — green run URL, head SHA, and any deviation (for example a macOS runner) with its reason
**Consistency Checks**: `gh pr checks --json state --jq 'all(.state=="SUCCESS" or .state=="SKIPPED")' | grep -qx true` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): record the green pull request`

## Step 3: Merge with a merge commit
**Goal**: Land the campaign as one visible boundary whose subject and body are the ones written for it.
**Implementation Logic**:
`gh pr merge <pr> --merge`, never `--squash` or `--rebase`: the release tool reads one commit at a time, and a squash would replace a `feat` and its docs with a single entry. The lane is Self-merge — gates exist and `main` is unprotected. If anything refuses the merge (the harness, a permission classifier or the host), stop: do not retry, do not use `--admin`, do not push to `main`; hand the green pull request to the PI with the refusal as reported. After the merge, `git checkout main && git pull` so the local branch is not left behind the bump commit.
**Deliverables**: the merge commit on `main`
**Consistency Checks**: `git log --merges -1 --format=%s | grep -qx 'merge(plugin): publish umbod to the CrackingShells marketplace'` (expected: PASS)
**Commit**: `merge(plugin): publish umbod to the CrackingShells marketplace`

## Step 4: Record the first CI release
**Goal**: Prove the pipeline by its artifacts, and prove that a re-run costs nothing.
**Implementation Logic**:
Watch the release run to completion with `waiting-on-processes` (`wait_for.sh --cmd` polling `gh run list --branch main --limit 1 --json status,conclusion`, with `--ok`, `--fail` and `--timeout` so a crash, a hang and a timeout are reported as three different outcomes). Then verify artifacts, not logs: `git pull --tags`, the bump commit's subject, `git describe --tags --exact-match`, `gh release view v0.13.0`, and that `plugin.json`, `.claude-plugin/plugin.json` and `Cargo.toml` all say `0.13.0`. Trigger `workflow_dispatch` on `main` and confirm the second run reports nothing to release. If the run failed, follow the recovery section of `release.md` and dispatch a fresh run instead of re-running a stale one.
**Deliverables**: this leaf — the run URL, tag, release URL and the idempotent second run's conclusion
**Consistency Checks**: `git describe --tags --exact-match HEAD | grep -qx v0.13.0 && gh release view v0.13.0 >/dev/null` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): record the first CI release`

## Outcome (2026-12-08)

Merged by the PI as `72b9f35 merge(plugin): publish umbod to the CrackingShells marketplace (#1)`.
The release job then produced, in run 48028145212:

- bump commit `d60725e chore(release): 0.13.0 [skip ci]`;
- annotated tag `v0.13.0`, pointing at that commit (`git describe --tags --exact-match`);
- GitHub Release https://github.com/CrackingShells/Umbod/releases/tag/v0.13.0;
- `Cargo.toml`, `plugin.json` and `.claude-plugin/plugin.json` all at `0.13.0`;
- `CHANGELOG.md` with a `0.13.0` section listing the plugin feature.

Idempotency, run 48028957237 (`workflow_dispatch` on `main`): conclusion `success`, the
release step printed `nothing to release`, and neither `HEAD` nor the tag list moved.

Two workflow annotations were observed and are recorded as follow-ups rather than fixed
here: `actions/checkout@v4` still targets Node 20 (forced onto Node 24 by the runner), and
the `toolchain:` input passed to `dtolnay/rust-toolchain` is not one of its inputs — the
toolchain comes from the pinned `1.99` ref, so the build is correct but the input is dead.

