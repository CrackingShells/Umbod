# Coining `umbod` — Knowledge Transfer (v1)

Date: 2026-06-28

Supersedes `00-coining_skill_kt_v0.md`. v0 under-stated the central finding;
this revision foregrounds it.

Subject: a retrospective on *using* the `/coining-neologisms` skill to name this
project, written to improve the skill. The decision itself is in
[`coining-neologisms-report.md`](coining-neologisms-report.md).

## Headline finding: autonomy was NOT achieved

Run as intended, the skill **did not converge on an acceptable name on its own.**
A second agent — the human PI — had to intervene three times to redirect the
process. Two of those interventions changed the *direction* of the search; they
were corrective, not cosmetic. Without them, the autonomous trajectory would have
terminated at a demonstrably worse name, **and would have presented it with full
confidence** — which is precisely the "plausible-but-wrong" failure the skill's
own mapping-fidelity principle exists to prevent.

| # | Human intervention | What it exposed | Autonomous output if NOT corrected |
|:--|:---|:---|:---|
| 1 | "Why did you go toward Greek and Sanskrit?" | The skill's "don't default to Greek/Latin" rule failed to prevent the classical-default reflex. | Ship `diadoche` — whose anchoring exemplar (the Diadochi) is *anti-fidelity*. |
| 2 | "What about all the other concepts the skill instruments?" | Concept mapping was anchored on ONE feature (handoff), not the system's core relation. | Ship `tsugi` — maps a single axis; silent on asymmetry, fidelity, accountability. |
| 3 | "Keep probing earth languages; leverage your subagents." | The highest-leverage technique (multi-language fan-out) was not initiated by the skill or by me — the human prescribed both the breadth and the method. | Never run the 6-region mine; never surface `umbod`/`qepu`/`enderase`/`shaliaḥ`. |

**Counterfactual:** a fully autonomous run ends at iteration 1 or 2 — a
feature-anchored, classical-default name — and reports success. The good outcome
(`umbod`) exists *because* of external correction, not because the skill drove
the search to it.

## What this means for the skill's maturity

The skill's **machinery is sound** but **inert without a driver.** The
mapping-fidelity selector, family-mining, and Step-5 validation are all good
*instruments* — but nothing in the skill *forces* their rigorous use. In this
run, the human supplied the forcing pressure (diversity, completeness, breadth)
that the skill assumes will happen but does not compel. So the correct read is
not "useful skill, minor suggestions" — it is: **the skill is an assistant to a
vigilant operator, not yet an autonomous coiner. Its gaps are forcing functions,
and their absence is the difference between autonomous success and confident
failure.**

```mermaid
flowchart TD
    F1[Frame v1: handoff] --> M1[Mine: Greek/Sanskrit] --> P1[diadoche]
    P1 --> H1{{HUMAN: why Greek/Sanskrit?}}
    H1 -->|redirect| M2[Mine wider] --> P2[tsugi/wakala]
    P2 --> H2{{HUMAN: you named a feature}}
    H2 -->|redirect| F2[Frame v2: delegated faithful agency]
    F2 --> H3{{HUMAN: fan out across earth languages}}
    H3 -->|prescribes method| M3[6-region parallel mine] --> P3[umbod]
    style H1 fill:#fdd
    style H2 fill:#fdd
    style H3 fill:#fdd
```

The red nodes are the human's. Remove them and the chain stops at `diadoche`.

## Wins (the instruments that are genuinely good)

- **Mapping-fidelity as the overriding selector** is the skill's best idea — once
  *applied*, it cleanly ranked candidates. (It just wasn't *enforced*: round 1
  violated it and nothing flagged that.)
- **Family-mining** beat invention-from-scratch every time.
- **Step-5 validation** caught real issues (the `diadochy` crystallography
  collision; `umbod` PATH/crates.io availability).
- **The fan-out mine**, once the human prescribed it, was decisive and revealed
  cross-tradition *convergence* — strong evidence the concept was finally located.

Each win is about an *instrument*, not about the skill *driving the process*. That
distinction is the point of this report.

## Pain Points → Root Causes

| Pain point | Root cause |
|:---|:---|
| Classical-default reflex won round 1 | "Don't default to Greek/Latin" is a sentence, not a forcing function — no diversity requirement gates ranking. |
| Two rounds spent naming a feature (handoff) | Step 1 has no completeness gate; it trusts the framing that "arrives with the request," which for a rich system is a feature, not the core. |
| Best technique (fan-out) needed a human to invent it | Parallel mining is a parenthetical note, not a designed pattern with a partition + rubric. |
| Skill reported confidence at each wrong step | **No self-critique / no autonomous stop-and-rethink.** Nothing in the skill makes it doubt a frame or a classical pick without external challenge. This is the meta root cause behind all three. |

## Next-Cycle Changes — framed as "what would let the skill self-correct"

These are not polish; they are the forcing functions whose absence required a
human this time.

1. **Concept-completeness gate (Step 1):** enumerate everything the target
   instruments; state the core relation in one sentence; assert "core, not a
   feature." Recommend confirming the frame with the stakeholder *before* mining.
   → would have pre-empted intervention #2.
2. **Diversity requirement (Step 2):** ≥3 families incl. ≥1 non-Indo-European,
   produced *before* ranking, with an explicit "did I default to classical roots?"
   self-check. → would have pre-empted intervention #1.
3. **Fan-out mining as a first-class pattern:** ship the region partition + the
   per-agent rubric + the convergence heuristic. → would have pre-empted
   intervention #3.
4. **A self-critique step before recommending:** an adversarial pass that asks
   "is this a feature-name? did I default to a prestige language? what did I not
   mine?" — the autonomous substitute for the human challenges. *(New in v1, and
   the most important: it targets the meta root cause directly.)*
5. **Prescribe the scorecard** (candidate × relational axes + ergonomics +
   baggage; mapping-fidelity primary sort).
6. **Weight ergonomics/collision** explicitly for identifier targets; pre-filter
   collisions during mining, not only at Step 5.

## Artifacts to Preserve

- [`coining-neologisms-report.md`](coining-neologisms-report.md) — decision record.
- The 6-region fan-out partition + per-agent prompt contract — reusable harness.
- The relational-axis scorecard — format template.

## Open Questions

- Can the self-critique step (change #4) actually substitute for a human
  challenger, or does hard naming inherently need an external agent? This run is
  one data point that says: currently, yes, it needs one.
- How should ergonomics weigh against mapping-fidelity across target types
  (paper term vs. CLI vs. brand)?
