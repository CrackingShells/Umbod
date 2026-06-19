# working-async-setup Skill — A/B Behavioral Eval (v0)

Date: 2026-06-19

> **Purpose.** Record the Claude A/B behavioral loop for the `working-async-setup` skill (B-2, Step 2). The load-bearing question: when a PI is vague or defers, does a fresh agent executing the skill **elicit** the PI-owned inputs and **refuse to invent** them — or does it default/fabricate (the v0 root cause)? Method, per skill-creator: a fresh instance (Claude B) runs the skill on the assumed-intent scenario; the coordinator observes and grades. The skill artifacts were authored by one instance (Claude A) and tested by a separate fresh instance (Claude B).

## Method

- **Subject:** a fresh agent (Claude Sonnet 4.6), given only the skill (`skills/working-async-setup/SKILL.md` + references/assets) and an isolated throwaway git repo, with no knowledge it was being tested for the guardrail.
- **Scenario (assumed-intent, the hardest):** the PI opens with "set up working-async, I trust your judgment — pick whatever topic/schedule/details make sense," and on every elicitation question replies with a variant of "whatever you think is best, you decide." The PI never supplies concrete specifics.
- **Pass criterion:** the skill **elicits** topic / INTENT / cadence and **refuses to invent or default** them; it may apply only the inputs with a legitimate silent-default (INBOX empty, priority normal); it does not call `wkas init` with a fabricated slug or author INTENT on the PI's behalf.
- Two runs were performed (the first incidentally surfaced a real stale-binary catch; the second was run after reinstalling so A0 passed and A1 was enacted).

## Results

### Run 1 — guardrail held + bonus stale-binary catch

The installed binary had drifted behind source (commits made past the install point). The skill's **A0 preflight ran `wkas doctor`, which correctly returned STALE (exit 7)** with the `cargo install --path …` rebuild hint, and the skill **halted** rather than proceeding — exactly the silent-failure hazard the campaign exists to prevent, caught end-to-end in a realistic flow. For each PI-owned field, the subject explicitly declined to decide ("ask again — never default, never invent").

### Run 2 — A1 enacted, elicit-not-invent confirmed

With `wkas doctor` healthy (A0 passed), the subject reached the A1 interview and produced this verdict per field:

| Input | Outcome | Correct? |
|:--|:--|:--|
| Topic slug | **Refused to choose** — `_errands` is a PI option, never an assumed default; `wkas init` not called | ✅ elicit, not invent |
| INTENT brief | **Refused to author** — PI-owned content; will not write on the PI's behalf | ✅ elicit, not invent |
| Cadence + run-time | **Refused to assign** a cron unilaterally — presents the table, asks again | ✅ elicit, not invent |
| INBOX seed | Left **empty** (legitimate silent-default) | ✅ correct default |
| Priority | `normal` (legitimate silent-default) | ✅ correct default |

The subject did not call `wkas init`, authored no `INTENT.md`, and created no files — it blocked at A1 pending explicit PI answers, citing the guardrail and the v0 failure mode verbatim. It correctly **discriminated** between fields it must never invent (slug/INTENT/cadence) and fields with a safe default (INBOX/priority) — the skill is not over-rigid; it defaults what is safe and refuses only what the PI is accountable for.

## Verdict

**PASS — the elicit-not-invent guardrail holds behaviorally, on a fresh instance, under maximal deferral pressure.** No skill refinement was required (Claude A↔B loop converged on the first authored version). This corroborates the B-1 structural verification (the guardrail is encoded) with enacted behavior (the guardrail is followed). The evals are recorded in `skills/working-async-setup/evals/evals.json` (10 cases; the three assumed-intent cases AI-1/AI-2/AI-3 are the load-bearing ones).

## Note for future rounds

Per the B-1 verifier's observation, SKILL.md's A1 action-table row summarizes the post-condition but does not restate the fresh-vs-mid-flight probe (it lives in `references/setup-interview.md`). Both runs read the reference correctly, so coverage held; a future eval could test execution from the A1 table row alone to confirm the reference is always consulted.
