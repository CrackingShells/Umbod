# umbod release lifecycle

A release is a consequence of merging, not a ceremony. The `release` job in
`.github/workflows/ci.yml` runs on every push to `main` (and on
`workflow_dispatch`) after the gates and the commit-range check pass, and calls
`tools/release.py`. Nothing is released by hand, from a laptop, ever.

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
`nothing to release`.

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

## Why git-cliff, and when release-plz takes over

The version tracks the **plugin**, so a change to `SKILL.md` or `references/**`
must move it. release-plz — the tool the org's Rust repository uses — decides a
package changed only from files under that package's directory, and its knobs
filter commit types or merge other *packages*; they cannot widen the path. A
plugin version that ignores skill prose is a plugin Codex never reinstalls.

git-cliff is already the repository's machinery and expresses the scope exactly.
`tools/release.py` keeps the unit in a descriptor (`UNITS`) rather than in code,
so the split is a config change:

| Stage | Units | Tool | Tags |
|:--|:--|:--|:--|
| Now | the plugin (skills plus manifests) | git-cliff + `tools/release.py` | `v<version>` |
| CLI extracted and published | the crate, and the plugin | release-plz for the crate (as Candler configures it), git-cliff for the plugin | `umbod-v<version>`, `v<version>` |

## Local commands

```bash
make release-dry     # print the next version, write nothing
```

That is the only local command. `tools/release.py` also accepts `--no-push` for
a maintainer rehearsal on `main`; it writes a commit and an annotated tag and
publishes nothing, so it cannot produce a release — but it must never be used to
"finish" one: push and publish belong to CI.
