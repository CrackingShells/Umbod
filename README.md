# umbod

**umbod** is a framework for FSM-governed asynchronous delegated work between a principal and secondary agent.

In the exercised pattern, the principal is a human agent while the secondary is an LLM-agent. Technically, nothing prevents the principal to also be an artificial agent but it remains completely untested and of no immediate interest (as of 2026/06/28). It consists of:

- A Rust CLI (`umbod`) that enforces a finite-state-machine over work cycles: state persistence, and async communications between the principal and secondary agent.
- A agent skill (`umbod`) that the agent loads to drive a cycle: reading the current FSM state, executing the next work step, and emitting structured output for the principal's review.
- A companion setup agent skill (`umbod-setup`) for bootstrapping a new project.

The repository is also an agent plugin, published for Claude Code, Codex and
Agent Plugins 1.0 clients (`Cursor`, GitHub Copilot, VS Code, Kiro).

---

## Install

### The binary

The skills drive the `umbod` CLI, so a machine that runs a cycle needs it. It
installs from crates.io and needs a Rust toolchain (1.88 or newer):

```bash
cargo install umbod --locked
umbod doctor
```

`umbod doctor` reports how the binary was installed, whether a newer release
exists and whether the environment is sane. A healthy run exits 0. A warning
that a newer release exists, or that crates.io could not be reached, is
advisory: `doctor` still exits 0. `umbod doctor --offline` skips the lookup.

If `cargo` is missing, install nothing else first: the skills escalate rather
than improvising a cycle.

### The plugin

Umbod is listed in [`CrackingShells/Nest`](https://github.com/CrackingShells/Nest),
the organization's single plugin catalogue. A plugin that arrives without the
binary tells the agent to install it (`Binary missing? Install it` in both
skills).

#### Claude Code

```bash
claude plugin marketplace add CrackingShells/Nest
claude plugin install umbod@cracking-shells
```

#### Codex

```bash
codex plugin marketplace add CrackingShells/Nest
codex plugin add umbod@cracking-shells
```

#### Agent Plugins 1.0 clients

The [Agent Plugins 1.0 specification](https://agent-plugins.org/specification)
defines the package and leaves installation to each client. In VS Code:
Command Palette, **Chat: Install Plugin from Source**, this repository.

### Building from source (contributors)

This is the contributor path, for testing a work-in-progress checkout. Everyone
else uses `cargo install umbod --locked`.

```bash
cargo build --release --manifest-path skills/umbod/scripts/umbod/Cargo.toml
export PATH="$PWD/skills/umbod/scripts/umbod/target/release:$PATH"
umbod --version
```

`umbod doctor` then reports a `local` build and compares its commit with the
checkout. [`CONTRIBUTING.md`](CONTRIBUTING.md) has the details.

### What was verified

Claude Code is verified end to end: marketplace add, install, both skills
resolving from the plugin cache. Codex and Agent Plugins 1.0 clients are written
to their published manifests and checked structurally by `tools/check_plugin.py`;
they were not exercised with a live client here.

---

## Repository layout

| Path | Contents |
|---|---|
| `skills/umbod/` | The umbod skill (SKILL.md + references) |
| `skills/umbod/scripts/umbod/` | Rust crate, published as `umbod` — source for the CLI binary |
| `skills/umbod-setup/` | Companion setup skill |
| `plugin.spec.json` | The plugin's identity, the file the manifests are generated from |
| `plugin.json`, `.claude-plugin/plugin.json` | Generated manifests (Agent Plugins 1.0 / Codex, Claude Code) |
| `tools/` | `release.py` (CI release driver), `check_plugin.py` + `spawn_plugin.py` (structure and generation) |
| `.github/workflows/` | `ci.yml` (gates + release), `pr-title.yml` |
| `CONTRIBUTING.md`, `CHANGELOG.md`, `cliff.toml`, `cog.toml` | Conventions, changelog, bump policy, commit checker |
| `__roadmap__/`, `__reports__/`, `__canons__/` | Campaign roadmaps, reports, design canons |
| `tests/test_<N>/` | Validation sandboxes, local only: `/tests/` is ignored, so a clone has none |
| `tests/_tools/` | Helper scripts (`analyze_cycle_stream.py`, MCP config), local only |

A sandbox under `tests/test_<N>/` is created by hand, outside version control, and points its own `.claude/skills/umbod` at the live `skills/umbod`, so a rebuild of the crate is immediately visible inside it.


## Testing & validation

Manual cycle invocation, PATH setup, binary rebuild, stream analysis, and the
MCP configuration JSON are documented in:

[`skills/umbod/docs/testing-walkthrough.md`](skills/umbod/docs/testing-walkthrough.md)

---

## Releases

A merge to `main` is the release. CI regenerates `CHANGELOG.md`, moves the
version in `Cargo.toml`, `Cargo.lock` and both manifests together, commits
`chore(release): <version> [skip ci]`, tags `v<version>` and publishes the
GitHub Release. A second CI job then publishes the same version of the crate to
crates.io through Trusted Publishing, and skips a version that is already there,
so a re-run is harmless. Nothing is released from a laptop; the one exception is
the first publish of the crate, which the maintainer does by hand, once, before
CI takes over. The `crates-io` GitHub environment, limited to `main`, is what
lets a job publish. That bootstrap, the `PUBLISH_CRATE` switch that turns CI's
publishing on, the verification and the recovery steps are in
[`skills/umbod/scripts/umbod/docs/release.md`](skills/umbod/scripts/umbod/docs/release.md).

`make test`, `make check`, `make docs`, `make package`, `make hooks` and
`make release-dry` run the same checks CI runs, plus `claude plugin validate`
when that CLI is present.

## License

AGPL-3.0-or-later; see [`LICENSE`](LICENSE).

---

## About the name

*umbod* is the Old Norse word *umboð* — a **mandate or commission to act on someone's behalf** (*um-* "about, concerning" + *boð* "bidding, commission"). It lives on in modern Icelandic, where *umboð* is the legal term for the authority (power of attorney) to act for someone else, and the holder of that mandate is an *umboðsmaður* (an *umbodsman*). That is exactly what this framework instruments: an agent advancing an *absent* principal's intent in good faith, within bounds and accountably, and across time.

**Pronunciation:** "UM-bod" — /ˈʌm.bɒd/ — two syllables, stress on the first: *um* as in "umbrella", *bod* as in the slang for "body".
