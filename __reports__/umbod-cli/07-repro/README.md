# Round 07 repro corpus

Bash scripts behind [07-repair_retirement_and_state_damage_findings_v0.md](../07-repair_retirement_and_state_damage_findings_v0.md),
written against v0.10.0 (`ee798af`). They build throwaway projects and inject one fault each.

```bash
UMBOD_BIN=/path/to/umbod bash verify/v.sh
```

- `UMBOD_BIN` (required): binary under test.
- `UMBOD_REPRO_WORK` (optional, default `${TMPDIR:-/tmp}/umbod-repro`): where sandboxes are created.
  Nothing is written next to the scripts.

| Dir | Origin | Contents |
|---|---|---|
| `verify/` | coordinator | `v.sh`: tagless clone + `--abort-prior`, staged-file sweep, broken-sibling bricking, concurrent `ask`; `status_shapes.sh`: `repair --confirm` on five STATUS shapes |
| `faults/` | fault-injection agent | `lib.sh` + one script per scenario family (`s1*` interrupts/kills, `s2*` hand edits, `s3` git-level, `s4` structure, `s5*` concurrency, `s6*` follow-ups, `s7` registry/ack) |
| `audit/` | code-audit agent | `t1`–`t5`: unrepairable QUESTIONS, non-UTF-8 INTENT overwrite, STATUS apply failures, uncommitted-write fallout, hook after "repaired" |

Expected v0.10.0 behaviour is recorded in the findings report; v0.11.0 is expected to invert every
damaging outcome (the campaign's L2 verifier reruns this corpus). Kill-timing scripts (`s12*`, `s13*`)
are timing-dependent and illustrative, not deterministic.
