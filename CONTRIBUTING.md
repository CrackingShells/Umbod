# Contributing

Umbod is one plugin: the `umbod` CLI, its skill and the setup skill, released
together. This file says how a change is written, which lane it lands through,
and how it becomes a release. The roadmap tooling, the skills and the crate each
carry more detail where it matters.

## Commit messages

Conventional Commits, with a mandatory scope:

```
type(scope): description

[why it changed]

[optional footers]
```

Types: `feat`, `fix`, `perf`, `refactor`, `style`, `test`, `docs`, `build`, `ci`,
`chore`, `revert`, `merge`, `rdm`, `report`, `design`.

- `feat`, `fix`, `perf` and `refactor` change the plugin; the rest do not
  release on their own.
- `rdm` is roadmap bookkeeping, `report` a document under `__reports__/`, and
  `design` a canon under `__canons__/`. They never release.
- `merge` is the type of a merge subject; it releases nothing.
- The scope names the topic — a campaign, a leaf task, a module, a document —
  never an action (`update`, `fix`, `misc`). Scopes are not enumerated: an
  umbod scope is usually the name of the campaign or module the commit serves.

The subject is imperative, lowercase after the colon, has no trailing period and
fits in 72 characters. The body says why the change exists; the diff already says
what changed, so a body that restates the diff is missing the point.

Enforced by `cog check` in CI (`.github/workflows/ci.yml`) over every commit a
pull request adds and every commit a push lands. Locally, `make hooks` installs
the same check as a `commit-msg` hook; the hook fails open when `cog` is absent,
because a contributor without the tool must not be blocked.

## Integration lanes

Released paths: `skills/**`, `plugin.json`, `.claude-plugin/**`.
Release-type commits: `feat` (minor), `fix`, `perf`, `refactor` (patch), any
`BREAKING CHANGE` footer (major from 1.0; while below 1.0 a breaking change
bumps minor, which `cliff.toml` sets).

| Lane | This repository |
|:--|:--|
| Reviewed PR | A campaign or multi-leaf feature branch landing; a `BREAKING CHANGE`; `.github/workflows/**`, `cog.toml`, `cliff.toml`, `tools/release.py`, `tools/check_plugin.py`, repository settings; a persisted contract such as a plugin manifest schema or the state file format; doubt |
| Self-merge PR | A release-type commit, or any change under a released path, that is self-contained: one unit, no machinery, no persisted contract, undone by one revert. Gates must be green on the merged head; a refused self-merge is handed to the maintainer rather than worked around |
| Direct | Releases nothing and touches no released path: `__reports__/`, `__roadmap__/`, `__canons__/`, `README.md`, `CONTRIBUTING.md`, typo and link fixes outside released paths. `git pull --ff-only`, integrate, push; if `main` refuses the push, open a PR instead |

`main` is not protected; the lanes are convention and CI is the backstop. A push
that turns out to be release-type is still released by the same job, and the
commit-range check still runs on it.

## Versioning

Releases are cut by CI after a merge to `main`; never run a release locally.

- Tool: `git-cliff` (bump policy in `cliff.toml`), driven by `tools/release.py`.
- Tag format: `v<version>`, one line for the whole plugin.
- Changelog: `CHANGELOG.md` at the repository root, rewritten by the release job.
- Bump commit: `chore(release): <version> [skip ci]`, carrying the version in
  `skills/umbod/scripts/umbod/Cargo.toml`, `Cargo.lock`, `plugin.json` and
  `.claude-plugin/plugin.json`. All four move together: a manifest whose version
  does not change tells Codex nothing changed, and it silently never reinstalls.
- Published to: the CLI is the crate `umbod` on crates.io, installed with
  `cargo install umbod --locked`; the plugin is installed from this repository
  through `CrackingShells/Nest`.
- Channels: `main` only.

The crate and the plugin share one version: a `SKILL.md` or `references/**`
change releases, and so does a change to the root manifests, and CI's `publish`
job then publishes the same version of the crate to crates.io (a code-identical
patch when only prose changed). `tools/release.py`'s `UNITS` list is where that
scope lives; its one unit already carries the crate's version files.

## Branches and integration

- Campaign work uses `milestone/<campaign>`, with leaves on `task/<leaf>`; other
  work uses `<type>/<topic>`. Both shapes are flat — no nested branch namespaces.
- Land a branch by rebasing it onto its parent's current tip, re-running the
  gates, then `git merge --no-ff`. The merge commit names the unit of work:
  `merge(<scope>): <what lands>`. Never fast-forward a finished unit, never
  squash, never rebase-merge.
- A pull request's title becomes the merge subject and its body the merge body.
  The title must read `merge(<scope>): <what lands and why>` (CI checks it in
  `pr-title.yml`), stay within 72 characters including GitHub's ` (#<n>)`, and
  carry no release type of its own.
- Pull `main` after every merge: the release job may have pushed a bump commit,
  and a stale local `main` makes the next branch start behind.

## Local builds

Users install the CLI with `cargo install umbod --locked`. A contributor
testing a work-in-progress checkout builds it instead:

```bash
cargo build --release --manifest-path skills/umbod/scripts/umbod/Cargo.toml
export PATH="$PWD/skills/umbod/scripts/umbod/target/release:$PATH"
```

Putting `target/release` first on `PATH` shadows a registry install. `umbod
doctor` reports the other binary as `shadowed-by` under `Install`; `which -a
umbod` lists both.

For a local build, `umbod doctor` reports `source: local` and compares the
commit the binary was built from (`built-from`) with the HEAD of its source
directory (`source-dir`). A dirty tree at build time is a warning and exits 0.
A commit made after the build makes it `stale`: `doctor` exits 7 and names the
rebuild command. The crates.io lookup is skipped for a local build.

To return to the published release, remove `target/release` from `PATH` and run
`cargo install umbod --locked`. `umbod doctor` should then report `source:
registry`.

## Local gates

`make test`, `make check`, `make docs`, `make package`, `make hooks` and
`make release-dry` run the same checks CI runs, plus `claude plugin validate`
when that CLI is present. `make test`, `make docs`, `make check` and
`make package` are the gates a change passes before it lands. Nothing here
reformats the tree: the crate is not `cargo fmt`-clean today, and a formatting
run is a separate decision.

## Licensing

Contributions are accepted under AGPL-3.0-or-later, the license in `LICENSE`.
