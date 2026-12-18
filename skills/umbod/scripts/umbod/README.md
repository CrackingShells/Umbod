# umbod

`umbod` is the command-line half of **umbod**, a framework for FSM-governed
asynchronous work delegated between a principal and an agent. It enforces a
finite-state machine over work cycles: state persistence, sealed cycle
artifacts, and asynchronous communication between the two parties.

## Install

```bash
cargo install umbod --locked
```

A Rust toolchain is required. The binary is installed to `~/.cargo/bin`.

## Check

```bash
umbod --version
umbod doctor
```

`doctor` reports how this binary was installed, whether a newer release exists
and whether the environment (git, branch, agent identity) is sane.

## More

- Repository and agent plugin (Claude Code, Codex, Agent Plugins): <https://github.com/CrackingShells/Umbod>
- Command reference: <https://github.com/CrackingShells/Umbod/blob/main/skills/umbod/scripts/umbod/docs/cli.md>
- Issues: <https://github.com/CrackingShells/Umbod/issues>

Licensed under AGPL-3.0-or-later.
