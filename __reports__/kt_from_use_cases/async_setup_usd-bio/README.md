# async_setup — reports

Meta-process records for wiring a project into the `working-async` framework.
Captured here (rather than under a domain topic) because the intent is to distill
these steps into a reusable **"async-setup" skill** that standardizes the bootstrap
across projects.

## Documents

### Round 01 (2026-06-18)

- **[01-knowledge_transfer_v1.md](01-knowledge_transfer_v1.md)** — *latest* —
  v1 revision after a design review with the PI. Reframes the bootstrap around the
  **elicit-vs-execute** principle ("the LLM is an enhanced keyboard for the PI"), adds
  a setup-interview spec, corrects v0's assumed topic/cadence, adds a cadence→cron
  mapping, and surfaces the **per-topic vs. per-project cadence** fork.

### Round 00 (2026-06-18)

- **[00-knowledge_transfer_v0.md](00-knowledge_transfer_v0.md)** — as-built record
  (superseded by v1, still valid). The original 5-step workflow, INTENT decision
  framework, reusable templates, and the prompt↔CLI drift gotcha.

## Status

- KT report: v1 done — `01-knowledge_transfer_v1.md` (supersedes v0).
- Open items feeding the skill design: resolve per-topic vs. per-project cadence
  (recommend agent self-gating now, `wkas` eligibility-gating later); confirm
  `wkas next --explain` / `wkas wake <slug>` status with engineers; define multi-topic
  loop ordering; decide on a workspace-level init step. See the report's Open Questions.
