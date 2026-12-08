# Release Pipeline

**Goal**: One release script, one message checker and two workflows cut every release from CI, runnable locally in a dry mode.
**Pre-conditions**:
- [ ] `packaging` merged: `plugin.json` and `.claude-plugin/plugin.json` exist and agree with `Cargo.toml`
- [ ] `release_scope` merged: `cliff.toml` and `CHANGELOG.md` sit at the repository root
- [ ] `git-cliff` 2.13.1, `python3` 3.11+ (for `tomllib`), `gh` available locally
**Success Gates**:
- ⬜ `python3 tools/release.py --dry-run` prints `nothing to release` on a tagged HEAD and a `next vX.Y.Z` line when a release-type commit is pending, and writes nothing to the worktree
- ⬜ `python3 -c "import tomllib; ..."` over `cog.toml` shows `rdm`, `report`, `design` and `merge` types and a `[git_hooks.commit-msg]` script
- ⬜ Both workflow files parse as YAML and every `uses:` is pinned to a 40-character commit SHA with the tag in a comment
- ⬜ The `release` job is the only job with `contents: write`, and `concurrency` cancels pull-request runs only
- ⬜ `make -n check`, `make -n test`, `make -n docs`, `make -n hooks` each print the documented command
**References**: [R01 §"Release pipeline shape"](/Users/hacker/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md) — job graph, tokens, what each workflow owns; [R02 runbook](/Users/hacker/Documents/src/CrackingShells/Umbod/skills/umbod/scripts/umbod/docs/release.md) — the procedure being automated

## Step 1: Script the release runbook for CI
**Goal**: Turn the manual runbook into one idempotent command whose unit descriptor can grow a second release line without a rewrite.
**Implementation Logic**:
`tools/release.py` holds `UNITS = [{"name": "umbod", "paths": ["skills/**", "plugin.json", ".claude-plugin/**"], "version_files": ["skills/umbod/scripts/umbod/Cargo.toml", "skills/umbod/scripts/umbod/Cargo.lock", "plugin.json", ".claude-plugin/plugin.json"], "tag_format": "v{version}"}]` and these functions, in order: `next_version` (`git cliff --bumped-version` with one `--include-path` per entry in `paths`; a non-zero exit means nothing to release), `bump_versions` (the crate manifest and lock, then both manifests written as JSON, so no text substitution can corrupt them), `regenerate_changelog` (`git cliff --tag <next>`), `verify_tree` (`tools/check_plugin.py --spec plugin.spec.json` and `plugin.json` version == `Cargo.toml` version), `commit_release` (`chore(release): <version> [skip ci]`), `tag_release` (annotated `v<version>`), `push` (HEAD:main plus the tag), `create_release` (`gh release create --generate-notes`).
Guards, all before any write: exit 0 when the tag already exists (a re-run must cost nothing); refuse when the worktree is dirty; refuse when `main` is not the checked-out branch. `--dry-run` runs the first two steps and prints the outcome. The version bump has to include both manifests because a stale `plugin.json` version makes Codex never reinstall.
**Deliverables**: `tools/release.py` — `UNITS`, `next_version`, `bump_versions`, `regenerate_changelog`, `verify_tree`, `commit_release`, `tag_release`, `push`, `create_release`, `main`
**Consistency Checks**: `python3 tools/release.py --dry-run | grep -Eq '^(next v[0-9]+\.[0-9]+\.[0-9]+|nothing to release)$'` (expected: PASS)
**Commit**: `ci(release): script the release runbook for CI`

## Step 2: Verify commit messages with cocogitto
**Goal**: Make the commit vocabulary that `cliff.toml` already assumes checkable, in the same tool the org's Rust repository uses.
**Implementation Logic**:
Author `cog.toml` with `[commit_types]` covering `feat`, `fix`, `perf`, `refactor`, `style`, `test`, `docs`, `build`, `ci`, `chore`, `revert`, `merge`, `rdm`, `report` and `design` — the exact set `cliff.toml` parses, so a type the bump policy skips is still a valid type to write. `tag_prefix = "v"` matches the existing tag line; `ignore_merge_commits = false` because merge subjects are written in the vocabulary (`merge(<scope>): …`). No `scopes` key: Umbod scopes are campaign and topic names, and a closed list would reject the next campaign's name at commit time. `[git_hooks.commit-msg]` carries a shell script that rejects a subject without a `type(scope): ` shape or longer than 72 characters, then runs `cog verify --file`, and exits 0 when `cog` is not installed so a contributor without it is never blocked.
**Deliverables**: `cog.toml` — `[commit_types]`, `tag_prefix`, `ignore_merge_commits`, `[git_hooks.commit-msg] script`
**Consistency Checks**: `python3 -c "import tomllib; c=tomllib.load(open('cog.toml','rb')); t=set(c['commit_types']); assert {'rdm','report','design','merge'} <= t and c['tag_prefix']=='v' and 'cog verify' in c['git_hooks']['commit-msg']['script']"` (expected: PASS)
**Commit**: `ci(release): verify commit messages with cocogitto`

## Step 3: Gate and release from main
**Goal**: Every pull request is gated before it lands, and every landing that releases something is released by the same workflow.
**Implementation Logic**:
`.github/workflows/ci.yml` with four jobs, mirroring the org's Rust repository: `changes` (`dorny/paths-filter`; a pull request touching only `__reports__/`, `__roadmap__/`, `__canons__/` or markdown outside the skills skips the gates, and a push to `main` always runs them), `gates` (`ubuntu-latest`: `cargo test --locked`, `cargo build --release` + `cargo run --example regen_docs -- --check`, `python3 tools/check_plugin.py --root . --spec plugin.spec.json`), `commits` (cocogitto install-only plus a git identity, checking `base..head` on a pull request and `before..after` on a push, with the zero-`before` first push checked as `HEAD^..HEAD`), and `release` (`needs` all three jobs, `if` main push or dispatch, `contents: write`, `fetch-depth: 0`, `python3 tools/release.py`).
Workflow-level `permissions: contents: read` keeps the write token out of every other job. `concurrency` groups by workflow and ref and sets `cancel-in-progress` to `github.event_name == 'pull_request'`, so a landing is never cancelled mid-release. Every `uses:` is pinned to a full SHA with the tag in a trailing comment. No `paths` filter on the triggers: a workflow skipped by `paths` leaves required checks pending forever.
**Deliverables**: `.github/workflows/ci.yml` — jobs `changes`, `gates`, `commits`, `release`
**Consistency Checks**: `python3 -c "import yaml,re; w=yaml.safe_load(open('.github/workflows/ci.yml')); assert set(w['jobs'])=={'changes','gates','commits','release'}; assert w['jobs']['release']['permissions']=={'contents':'write'}; assert all(p=='ubuntu-latest' for j in w['jobs'].values() for p in [j.get('runs-on')] if p)"` (expected: PASS)
**Commit**: `ci(release): gate and release from main`

## Step 4: Check the pull request title as the merge subject
**Goal**: Keep the merge commit readable and non-releasing, on its own workflow so a title edit never cancels the gates.
**Implementation Logic**:
`.github/workflows/pr-title.yml` runs on `opened, edited, reopened, synchronize` with its own concurrency group. It requires the `merge(<scope>): <what lands>` shape, rejects a subject longer than 72 characters minus the ` (#<n>)` suffix GitHub appends, and then runs `cog verify --file` on the title. A release type in the title would give the merge commit its own changelog entry on top of the commits it wraps, which is why the shape is `merge`, a non-releasing type.
**Deliverables**: `.github/workflows/pr-title.yml` — job `title`
**Consistency Checks**: `python3 -c "import yaml; w=yaml.safe_load(open('.github/workflows/pr-title.yml')); assert w[True]['pull_request']['types']==['opened','edited','reopened','synchronize']; assert 'merge' in str(w['jobs']['title'])"` (expected: PASS)
**Commit**: `ci(release): check the pull request title as the merge subject`

## Step 5: Expose the repository gates as make targets
**Goal**: One discoverable command per gate, so a human or an agent runs the same thing CI runs.
**Implementation Logic**:
`Makefile` with `test` (`cargo test --locked --manifest-path skills/umbod/scripts/umbod/Cargo.toml`), `check` (`python3 tools/check_plugin.py --root . --spec plugin.spec.json` and `claude plugin validate .claude-plugin/plugin.json` when `claude` is present), `docs` (`cargo build --release` then `cargo run --example regen_docs -- --check` against the release binary), `hooks` (`cog install-hook commit-msg`; documented as writing into the common git dir, so one install serves every linked worktree), and `release-dry` (`python3 tools/release.py --dry-run`). `.PHONY` for all of them; no target may reformat or rewrite files.
**Deliverables**: `Makefile` — targets `test`, `check`, `docs`, `hooks`, `release-dry`
**Consistency Checks**: `for t in test check docs hooks release-dry; do make -n $t >/dev/null || exit 1; done` (expected: PASS)
**Commit**: `build(repo): expose the repository gates as make targets`
