# `umbod discover --recursive` parallel walk — Findings (v0)

Date: 2026-09-24

---
type: findings
topic: umbod-cli
date: 2026-09-24
version: v0
prior-version: none
key-metric: discover_recursive_wall_time_default_jobs: 1.54 s (prior: 4.98 s at v0.9.2, delta: -3.44 s, 3.2x faster)
decision-required: confirm
---

## Headline Result

metric: median wall time, `umbod discover ~/Documents --recursive`, warm cache, default jobs
value: 1.54
unit: seconds (5 runs, median; `-j 4` = the default on this machine)
prior: 4.98 s (v0.9.2, sequential walkdir)
direction: down (3.2x faster), with an identical candidate set

## Results Tables

### Wall time per setting (5 warm runs each, after one untimed warm-up)

| Setting | Median (s) | Min–max (s) | System CPU per run (s) | vs v0.9.2 |
|---|---|---|---|---|
| v0.9.2 (walkdir, sequential) | 4.98 | 4.96–5.01 | 1.87 | 1.00x |
| `-j 1` | 5.81 | 5.75–5.85 | 2.05 | 0.86x (slower) |
| `-j 2` | 2.49 | 1.86–3.07 | 2.0 | 2.0x |
| `-j 4` (default here) | 1.54 | 1.46–1.66 | 2.2 | 3.2x |
| `-j 8` | 1.30 | 1.11–1.38 | 3.3 | 3.8x |
| `-j 16` | 1.57 | 1.44–1.66 | 8.4 | 3.2x |
| default (no `-j`) | 1.62 | 1.47–1.79 | 2.2 | 3.1x |

### Tree and machine

| Property | Value |
|---|---|
| Tree | `~/Documents`, about 56,600 non-hidden dirs (`find -type d -not -path '*/.*'`; approximate: it does not prune `__threads__` as discover does) |
| Candidates found | 13 (identical in both binaries) |
| Machine | 12 logical CPUs (6 performance cores), macOS 26.6.2, APFS internal SSD (`/dev/disk3s5`) |
| Binaries | v0.9.2 built from tag `v0.9.2` in scratch; new binary built from the integration branch at `7ef08dc` (reports `0.9.2 (a24e1de…, dirty)` because the version bump has not happened yet) |
| Isolation | scratch `UMBOD_CONFIG_DIR`; no `--confirm`; stdout and stderr discarded |

### Real-tree parity

| Comparison | Result |
|---|---|
| `diff` human stdout, v0.9.2 vs new `-j 4` | empty |
| `diff` `--json` stdout, v0.9.2 vs new `-j 4` | empty |

## Observations

| Signal | Baseline / Expected | Observed [source] | Interpretation |
|---|---|---|---|
| Default speedup | PI asked for "at least 2 jobs, if not 4" to make it faster | 3.2x at `-j 4` [source: bench loop, this report] | The walk is filesystem-latency bound (v0.9.2 ran at 42% CPU). Parallel `readdir` hides that latency, which is the whole gain. |
| Best setting | Gains should flatten once disk parallelism saturates | `-j 8` is best at 1.30 s. Its min–max range does not overlap `-j 4`'s. [source: bench loop] | `-j 8` is measurably faster than 4 (by 0.24 s, 15%), at +50% system CPU. |
| Oversubscription | More threads than performance cores should stop helping | `-j 16` is back to 1.57 s at 8.4 s system CPU (3.8x `-j 4`'s) [source: bench loop] | Lock and scheduler contention dominate past about 8 threads. The 64 cap only prevents a thread-spawn panic; it is not a tuning value. |
| Single-thread cost | `-j 1` ≈ v0.9.2 | `-j 1` is 17% slower than v0.9.2 (5.81 vs 4.98 s) [source: bench loop] | This is `ignore`'s per-entry overhead (a work queue even with 1 thread). It only matters to explicit `-j 1` users or single-CPU machines. |
| Cold vs warm cache | The first run is slower | An earlier probe of v0.9.2 took 10.1 s cold, versus 4.98 s warm [source: coordinator probe before dispatch] | All table numbers are warm-cache. Cold-cache runs cannot be forced without `sudo purge`, so they were not measured. |

## Charts & Visualizations

Median wall time in seconds (shorter is better), `~/Documents`, warm cache; brackets show min–max:

```
v0.9.2   |##################################################  4.98  [4.96-5.01]
-j 1     |##########################################################  5.81  [5.75-5.85]
-j 2     |#########################  2.49  [1.86-3.07]
-j 4 *   |###############  1.54  [1.46-1.66]
-j 8     |#############  1.30  [1.11-1.38]
-j 16    |################  1.57  [1.44-1.66]
          0s        1s        2s        3s        4s        5s
          (* = default on this 12-CPU machine; one '#' = 0.1 s)
```

Caption: the speedup saturates at about 8 threads and regresses at 16. The default of 4 captures about 85% of the best case at two-thirds of its system CPU.

## Contradictions & Surprises

- `-j 1` is slower than the sequential code it replaced. One code path for every `-j` value, which the campaign locked, costs 17% at `-j 1`.
- `-j 2` has by far the widest spread (1.86–3.07 s), and its runs got steadily slower one after another. The likely cause is scheduling onto efficiency cores; it was not investigated.

## Steering Questions

- [now] Keep the default at `min(4, CPUs)`, or raise it to `min(8, CPUs)` for a further 15% (0.24 s here) at +50% system CPU? The recommendation is to keep 4: it matches your stated preference, the absolute gain is small, and `-j 8` is one flag away.
- [later] Is the 17% `-j 1` regression worth a sequential fast path? It would bring back a second walk implementation, which the single-code-path design avoided on purpose. The recommendation is no, unless single-CPU hosts turn out to matter.
- [later] Measure on a network or HPC filesystem (e.g. a cluster home directory), where per-`readdir` latency is far higher and more threads may pay off well beyond 4.

## Pointers

- Campaign: [`__roadmap__/umbod-v0-10-0-list-discover/`](../../__roadmap__/umbod-v0-10-0-list-discover/README.md)
- Leaf spec: [`discover_parallel_walk.md`](../../__roadmap__/umbod-v0-10-0-list-discover/discover_parallel_walk.md)
- Walk implementation: `skills/umbod/scripts/umbod/src/commands/discover.rs` (`candidate_dirs_recursive`, `default_jobs`, `MAX_JOBS`)
- Parity oracle: `discover::tests::parity` (9 fixtures × jobs 1/2/4/8)
