# umbod

**umbod** is a framework for FSM-governed asynchronous delegated work between a principal and secondary agent.

In the exercised pattern, the principal is a human agent while the secondary is an LLM-agent. Technically, nothing prevents the principal to also be an artificial agent but it remains completely untested and of no immediate interest (as of 2026/06/28). It consists of:

- A Rust CLI (`umbod`) that enforces a finite-state-machine over work cycles: state persistence, and async communications between the principal and secondary agent.
- A agent skill (`umbod`) that the agent loads to drive a cycle: reading the current FSM state, executing the next work step, and emitting structured output for the principal's review.
- A companion setup agent skill (`umbod-setup`) for bootstrapping a new project.

---

## Repository layout

| Path | Contents |
|---|---|
| `skills/umbod/` | The umbod Claude Code skill (SKILL.md + references) |
| `skills/umbod/scripts/umbod/` | Rust crate — source for the `umbod` CLI binary |
| `skills/umbod-setup/` | Companion setup skill |
| `tests/test_<N>/` | Validation sandboxes (each symlinks the live skill) |
| `tests/_tools/` | Helper scripts (`analyze_cycle_stream.py`, MCP config) |

Each sandbox under `tests/test_<N>/` carries a symlinked copy of the live skill (`tests/test_<N>/.claude/skills/umbod → skills/umbod`), so any rebuild of the crate is immediately visible inside every sandbox.

> **Note:** The working directory on disk is named `async_work_style`. That name is historical and is not being renamed; all absolute paths in scripts and commands reflect it as-is.

---

## Testing & validation

Manual cycle invocation, PATH setup, binary rebuild, stream analysis, and the
MCP configuration JSON are documented in:

[`skills/umbod/docs/testing-walkthrough.md`](skills/umbod/docs/testing-walkthrough.md)

---

## About the name

*umbod* is the Old Norse word *umboð* — a **mandate or commission to act on someone's behalf** (*um-* "about, concerning" + *boð* "bidding, commission"). It lives on in modern Icelandic, where *umboð* is the legal term for the authority (power of attorney) to act for someone else, and the holder of that mandate is an *umboðsmaður* (an *umbodsman*). That is exactly what this framework instruments: an agent advancing an *absent* principal's intent in good faith, within bounds and accountably, and across time.

**Pronunciation:** "UM-bod" — /ˈʌm.bɒd/ — two syllables, stress on the first: *um* as in "umbrella", *bod* as in the slang for "body".
