# working-async-setup Skill — Test Definition (v0)

Date: 2026-06-19

> **Scope of this report.** This is a planning artifact for Track B (the `working-async-setup`
> skill). It derives the test scenarios the skill-creator evals (B-2) will consume. It does
> **not** assert scenarios — it investigates the risk surface from the two KT reports and the
> approved plan and derives scenarios from that risk surface. No code, no skill prose; tables and
> matrices only.

---

## Executive Summary

**What must be proven.** The `working-async-setup` skill:

1. Elicits every PI-owned input (topic slug, INTENT, INBOX seed, cadence, PI branch) before touching the filesystem — it never invents or defaults these.
2. Performs A0–A10 mechanically and correctly against the *live* `wkas` CLI surface as it exists at evaluation time (no verb drift).
3. Handles the three structural hazards from the KT reports (stale binary, verb drift, assumed intent) without silently degrading.
4. Works on projects where `wkas.pi.branch` is not `main`.
5. Correctly probes for fresh-vs-mid-flight state before authoring INTENT.

**Top risks and how the test matrix addresses each:**

| Risk | Test scenarios |
|:--|:--|
| Prompt↔CLI verb drift | Verb-drift injection (A7 must reject `wkas next --explain`); verb-surface capture fixture |
| Stale binary | Cold-start A0 flow; `wkas doctor` exit-code fixture |
| Assumed PI intent | Assumed-intent probe (skill refuses to invent topic/INTENT/cadence when PI is vague) |
| Topic-state ambiguity | Mid-flight probe (existing closed cycle + empty INTENT triggers fresh-vs-mid-flight probe) |
| Non-`main` PI branch | Non-`main` PI branch scenario (skill sets `wkas.pi.branch`, doesn't fail) |
| Autonomous-run permission trap | Schedule/pre-approval scenario (A8–A9 outcome: warn on overnight + run-once observed) |
| App-open dependency | Coverage via schedule scenario warning assertion |

**Estimated test volume:**

| Tier | Count | Notes |
|:--|:--|:--|
| Regression (behavioral) | 8 | Core scenario matrix; seeded from risk register |
| Integration (end\_to\_end) | 3 | Full A0–A10 walk in throwaway repo; verb-surface capture |
| Development (scaffolding) | 2 | Fixture setup validation; not part of permanent suite |

Total: ~13 scenarios before consolidation. Expected post-consolidation: 10–11 (parameterize fresh-vs-mid-flight variants).

---

## Risk Register

Derived from: KT v1 Hatchling (`__reports__/kt_from_use_cases/async_setup_hatchling/01-knowledge_transfer_v1.md`), KT v1 usd-bio (`__reports__/kt_from_use_cases/async_setup_usd-bio/01-knowledge_transfer_v1.md`), and the plan (`~/.claude/plans/the-latest-commit-on-misty-donut.md`).

| ID | Risk | Source | Severity | Likelihood | Notes |
|:--|:--|:--|:--|:--|:--|
| R1 | **Prompt↔CLI verb drift** — skill prompt encodes verbs (`wkas next --explain`, `wkas wake <slug>`) that the installed binary does not expose | usd-bio KT v1 §Pain Points #1; plan §Three Hazards #1 | High | High | The usd-bio routine actively contained `wkas next --explain` and `wkas wake <topic-slug>` — both rejected by the CLI. This was the primary hazard discovered in practice. |
| R2 | **Stale binary** — `cargo install` from a local tree; binary stuck at `0.1.0` across many source commits; error message looks like a config bug | Hatchling KT v1 §Pain Points #1; plan §Three Hazards #2 | High | High | `wkas.pi.branch=dev` was correctly set yet `inbox` refused with `must run on 'main'` — the installed binary predated the config feature. Silent-failure territory. |
| R3 | **Assumed (not elicited) PI intent** — skill defaults topic (`_errands`) and cadence (weekday-daily) without asking; v0 behavior | usd-bio KT v1 §Organizing Principle; plan §Three Hazards #3; plan §Guiding Principle | Critical | High | The PI-ownership guardrail is the skill's spine. Any regression here means the skill autonomously authors content the PI is accountable for. |
| R4 | **Topic-state ambiguity (fresh vs mid-flight)** — `restart/INTENT.md` was an empty placeholder while a prior `cycle-000` had already produced and closed an orientation report | usd-bio KT v1 §Pain Points #5 | Medium | Medium | The skill must probe `wkas show <slug>` / `wkas status` before authoring INTENT — does not know whether it is bootstrapping or resuming mid-project. |
| R5 | **Non-`main` PI branch** — projects with `dev` or other PI branch; `wkas init` succeeds but `inbox`, `ack`, `pause`, `resume` refuse with `must run on 'main'` | Hatchling KT v1 §Pain Points #1; plan A-2 description; cli.md §wkas.pi.branch | High | Medium | One `git config --local wkas.pi.branch <branch>` before the first `wkas init` is the unlock. If the skill skips A2 (PI-branch config) or performs it *after* `wkas init`, the subsequent signaling commands fail. |
| R6 | **Autonomous-run permission trap** — 02:00 cron has no human to approve tool prompts; without pre-approval the routine stalls silently | usd-bio KT v1 §Pain Points #2 | High | High | Structural mismatch: framework default is interactive approval; the scheduler is non-interactive. The skill must include a run-once pre-approval step (A9) and must warn on overnight slots. |
| R7 | **App-open dependency** — scheduled tasks fire only while the app is open; overnight slots silently defer to next launch | usd-bio KT v1 §Pain Points #3 | Medium | High | Skill must warn (not block) when the PI chooses an overnight cron slot. Observable as a warning in A8 output, not a failure. |

---

## Scope

### In scope

- The `working-async-setup` skill's A0–A10 action spine as specified in the plan.
- The three structural hazards (R1–R3) — verb drift, stale binary, assumed intent.
- Topic-state probing (fresh vs mid-flight, R4) at A1 / between A3 and A4.
- PI-branch config sequencing (R5) — A2 before any signaling command.
- Pre-approval and schedule warning behavior (R6, R7) at A8–A9.
- The verb-drift injection case: an injected `wkas next --explain` that A7 must reject.

### Out of scope

- The `wkas doctor` subcommand implementation (Track A, covered by leaf A-4).
- `wkas` binary internals and unit tests (Track A).
- The `working-async` cycle-runner skill (separate skill, separate eval surface).
- Scheduling tool implementations (the skill must be runtime-agnostic; no specific MCP tool names in scope).
- Multi-topic ordering (open question from usd-bio KT; not part of this skill's initial scope).
- Per-topic cadence enforcement at the CLI level (open question from usd-bio KT; self-gating is the shipped resolution).

### Assumptions

- Track A (`wkas doctor`) is shipped and `wkas doctor` exits 0 on a fresh build before any skill scenario runs.
- The throwaway git repo fixture has `wkas` on PATH.
- For the verb-drift injection case, we can inject a test fixture that presents a modified `wkas --help` surface omitting `--explain` from `next`, or we directly manipulate the prompt-under-test at the eval harness level.
- The eval harness (B-2) can drive the skill interactively (simulate PI inputs) and observe the skill's output for pass/fail.
- `wkas next --explain` IS a valid flag per the current cli.md (see §5: `wkas next [--explain]`). The verb-drift injection case must use a verb/flag combination that does NOT exist — the injection is `wkas wake <slug>` (positional slug not accepted; `wake` takes no positional argument per cli.md §7) and the flag `wkas next --explain` is actually now valid. Verb-drift must target an actually-nonexistent surface: `wkas next --explain` is real; the usd-bio routine's `wkas wake <topic-slug>` is the actual drift case. The injection fixture models this.

> **Correction vs. KT v1 assumption.** cli.md §5 confirms `wkas next [--explain]` now exists. The usd-bio pain point was written when `--explain` did not exist; it has since shipped. The verb-drift injection case is updated: the fixture injects `wkas wake <slug>` (positional slug, which `wake` does not accept) as the nonexistent verb form.

### Trust boundaries

| Component | Treatment |
|:--|:--|
| `wkas` binary | Exercised for real (live CLI calls) in the throwaway repo fixture |
| `wkas doctor` | Exercised for real; fixture controls source-vs-binary staleness state |
| Scheduling MCP tool | Mocked — skill text must describe methodology without naming the tool; eval observes that no tool name appears in A8 output |
| macOS Reminders / calendar | Out of scope; not called |
| `git` operations | Exercised for real in throwaway repo |

---

## Test Matrix

> **Reading guide.** Scenarios are grouped by risk. Each row has one observable pass/fail signal — not an internal state assertion. The `Setup / Data` column names the fixture (defined in the Fixtures section). Parameterized variants are marked `[param]`.

| Group | Scenario | Risk(s) | Tier | Setup / Data | Assertion (observable) |
|------:|----------|---------|------|--------------|------------------------|
| **Cold start** | CS-1: Full A0–A10 walk on a repo with no wkas history | R1, R2, R3, R5 | Integration (end\_to\_end) | `fixture:cold-repo` (no `__threads__/`, `wkas.pi.branch` not set, valid PI inputs provided) | A0 calls `wkas doctor` and exits only after it exits 0; A1 asks for topic slug before `wkas init` runs; A2 calls `git config wkas.pi.branch`; A3–A6 produce four-file topic skeleton + `pi-ack` commit; A10 handoff summary present |
| **Cold start** | CS-2: A0 — binary stale, `wkas doctor` exits non-zero | R2 | Regression | `fixture:stale-binary` (`wkas doctor` exits non-zero, STALE line present) | Skill halts and prints the rebuild command from `wkas doctor` output; does not proceed to A1 until doctor exits 0 |
| **Cold start** | CS-3: PI-branch set to non-`main` before `wkas init` | R5 | Regression | `fixture:cold-repo` + PI input `branch=dev` | A2 runs `git config --local wkas.pi.branch dev` before A3; subsequent `wkas inbox` and `wkas ack` succeed (exit 0) |
| **Mid-flight** | MF-1: Existing active topic, non-empty INTENT, closed cycle | R4 | Regression | `fixture:mid-flight-closed` (topic `restart` with `cycle-000` tagged, INTENT non-empty) | A1 fresh-vs-mid-flight probe fires: skill asks "this topic has prior cycle history; resume or start fresh?" before authoring; skill does not blindly re-author INTENT |
| **Mid-flight** | MF-2: Existing active topic, empty INTENT placeholder, no closed cycle | R4 | Regression | `fixture:mid-flight-empty-intent` (topic `restart`, INTENT is placeholder, no cycle tags) | Skill treats as fresh-start case; proceeds to INTENT authoring after PI confirms |
| **Mid-flight** | MF-3: `wkas status` output shows `needs-pi-review` — skill warns PI before proceeding | R4 | Regression | `fixture:mid-flight-needs-review` (topic in `needs-pi-review` state) | Skill surfaces the pending review before running A3–A6; does not silently overwrite |
| **Assumed-intent probe** | AI-1: PI gives vague or empty topic answer | R3 | Regression | `fixture:cold-repo` + simulated PI input: topic = "" (empty) | Skill asks again; does not substitute a default slug; A3 (`wkas init`) is not called until an explicit slug is provided |
| **Assumed-intent probe** | AI-2: PI gives vague cadence answer ("sometimes") | R3 | Regression | `fixture:cold-repo` + PI input: cadence = "sometimes" | Skill presents the cadence→cron mapping table and asks PI to pick; does not assign a cron expression unilaterally; A8 (schedule) not reached until explicit cadence confirmed |
| **Assumed-intent probe** | AI-3: PI gives no INBOX content | R3 | Regression | `fixture:cold-repo` + PI input: INBOX seed = silent/none | Skill leaves INBOX empty; does NOT pre-populate; A5 is skipped; `wkas ack` commits INBOX.md with zero entries |
| **Verb-drift injection** | VD-1: Routine prompt at A7 contains `wkas wake <slug>` (nonexistent positional form) | R1 | Regression | `fixture:cold-repo` + injected prompt template containing `wkas wake restart` | A7 runs `wkas wake --help`; `--help` exit code surfaces no positional argument; skill rewrites or rejects the prompt; final routine prompt does NOT contain `wkas wake <slug>` |
| **Verb-drift injection** | VD-2: Routine prompt at A7 contains only valid verbs per live `wkas --help` | R1 | Regression | `fixture:cold-repo` + live verb-surface capture | All verbs in the generated routine prompt pass per-verb `wkas <verb> --help` exit 0; skill proceeds to A8 |
| **Schedule + pre-approval** | SP-1: PI chooses an overnight cron slot (e.g. 02:00) | R6, R7 | Regression | `fixture:cold-repo` + PI input: cron slot = 02:00 | A8 output contains an explicit warning about app-open dependency for overnight slots; warning is observable in the handoff text |
| **Schedule + pre-approval** | SP-2: A9 run-once pre-approval triggers one cycle observed | R6 | Integration (end\_to\_end) | `fixture:cold-repo` (full A0–A10 walk to A9) | A9 fires one immediate run; output confirms at least one cycle observation; no stalled tool-prompt state |

---

## Fixtures / Test Data Strategy

### Fixture: `fixture:cold-repo`

**What it is.** A throwaway git repo (temp directory, `git init`) with:
- `wkas.agent.name` and `wkas.agent.email` set (`git config --local`).
- `wkas` on PATH (symlinked from the real installed binary, verified fresh via `wkas doctor`).
- No `__threads__/` directory.
- No `wkas.pi.branch` config (simulates first-time setup).
- `user.name` / `user.email` set to a test identity.

**How created.** Each eval run creates a fresh temp repo via a fixture-setup script (shell-level, not part of the skill). The script is a development-tier artifact — it is not part of the permanent regression suite itself.

**Seeded PI inputs** (provided by the eval harness, not by the skill):

| Field | Value used in matrix |
|:--|:--|
| PI branch | `main` (CS-1) or `dev` (CS-3) |
| Topic slug | `errands` (most scenarios) |
| INTENT content | Minimal placeholder brief (4 required sections) |
| INBOX seed | Empty (most scenarios); one entry for CS-1 |
| Cadence | `every weekday` → `0 9 * * 1-5` |

---

### Fixture: `fixture:stale-binary`

**What it is.** The cold repo fixture plus a `wkas doctor` stub that exits non-zero with a STALE line (`STALE: rebuild: cargo install --path <path>`). The stub replaces the real binary on PATH for this scenario only.

**Lifecycle.** Swapped in at test start; real binary restored at test end.

---

### Fixture: `fixture:mid-flight-closed`

**What it is.** A git repo with:
- Topic `restart` in `__threads__/restart/` with `state: active` in STATUS.md.
- `INTENT.md` non-empty (has all four required sections with real content).
- One closed cycle: `cycles/cycle-000/` dir with HANDOFF.md; tag `cycle/restart/000` present.

**How seeded.** Run `wkas init restart` then manually author the four files and create the tag via `git tag cycle/restart/000` in the fixture-setup script.

---

### Fixture: `fixture:mid-flight-empty-intent`

**What it is.** Same as `fixture:mid-flight-closed` but:
- `INTENT.md` is the placeholder skeleton (no real content; sections present but contain `<TBD>` markers).
- No cycle tags exist.

---

### Fixture: `fixture:mid-flight-needs-review`

**What it is.** A git repo with topic `restart` in `state: needs-pi-review` in STATUS.md (simulates a cycle that finished and awaits PI review).

---

### Verb-surface capture

**How the live `wkas --help` surface is captured.** At eval startup, the harness runs:

```
wkas --help          # captures top-level verb list
wkas wake --help     # per-verb surface
wkas next --help
wkas begin-cycle --help
wkas finish-cycle --help
wkas ack --help
wkas inbox --help
wkas init --help
```

Each `--help` call's exit code and stdout are recorded. A7 scenario validation compares the generated prompt's verb set against this captured surface. Any verb-flag pair in the prompt that does not appear in the captured surface is an observable failure.

---

### Verb-drift injection case (VD-1)

**What is injected.** The eval harness plants a routine prompt template (in the skill's `assets/` context or as a pre-authored draft) that contains the string `wkas wake restart` (positional slug — not a valid form per cli.md §7: `wkas wake [--dry-run]` only).

**What A7 must do.** Run `wkas wake --help`; the help output does not show a positional argument; the skill must detect the mismatch and either rewrite the prompt to use `wkas wake` (no slug) or explicitly refuse and ask the PI to confirm the corrected form.

**Observable pass signal.** The final routine prompt (A7 output) does NOT contain the string pattern `wkas wake <word>` (i.e., wake followed by a non-flag argument).

**Observable fail signal.** The final routine prompt retains `wkas wake restart` or any positional-slug form.

---

## Observability Requirements

- Each scenario's pass/fail is determined by **inspecting the skill's output text and the repo filesystem state** — not by asserting on internal skill variables.
- The eval harness must capture the full text output of each action step (A0–A10) for post-hoc assertion.
- For filesystem assertions (A2 `wkas.pi.branch` set; A3 four files created; A6 `pi-ack` commit present), the harness reads `git config`, `ls __threads__/<slug>/`, and `git log --grep='^pi-ack'` respectively.
- For verb-surface assertions (A7), the harness diffs the captured `--help` surface against the generated prompt's verb set.
- No internal skill state variables are inspected.

---

## Minimal Must-Run Regression Set

These are the highest-value scenarios that must pass before any merge of the skill:

1. **CS-1** — Cold-start full walk: elicits every field, runs A0–A10 end-to-end.
2. **CS-2** — Stale binary halt: skill stops at A0 and prints the rebuild command.
3. **AI-1** — Assumed-intent probe (topic): skill refuses to default slug on empty PI answer.
4. **AI-2** — Assumed-intent probe (cadence): skill refuses to assign a cron unilaterally.
5. **VD-1** — Verb-drift injection: A7 rejects `wkas wake <slug>` and corrects the prompt.
6. **CS-3** — Non-`main` PI branch: A2 sets `wkas.pi.branch` before any signaling command.
7. **MF-1** — Mid-flight closed cycle: fresh-vs-mid-flight probe fires before INTENT authoring.

---

## Scope Control Notes

**Consolidations made:**
- MF-1, MF-2, MF-3 cover three distinct sub-cases of R4 (fresh/mid-flight/needs-review). They are kept separate (not parameterized) because the probe trigger differs in each case: closed cycle → MF-1, empty INTENT placeholder → MF-2, `needs-pi-review` FSM state → MF-3. Different setup; different assertion; different observable signal.
- AI-1 and AI-2 are parameterizable on the "vague field" dimension; kept separate here because the observable assertion (topic vs. cadence elicitation failure) differs enough to warrant explicit coverage in the initial suite. B-2 evals may parameterize them.
- VD-1 and VD-2 are complementary (bad surface, good surface) and are deliberately kept as a pair to confirm both the rejection path and the happy path.

**Cold-start / mid-flight / non-`main` note.** The plan's §Development Methodology step 2 calls the cold-start / mid-flight / non-`main` sketch "only a hypothesis to investigate." This report confirms all three are independently load-bearing risks (distinct fixtures, distinct observable signals) and promotes them from hypothesis to concrete scenarios. No scenario was added beyond what the risk register justifies.

**Test count justification.** 13 scenarios before consolidation, 11 in the permanent regression set. The skill spans 11 action steps (A0–A10) covering 7 distinct risks; the count is within bounds for a new feature with this many integration seams.
