# Coining `umbod` — Knowledge Transfer (v0)

Date: 2026-06-28

Subject: a retrospective on *using* the `/coining-neologisms` skill to name this
project, written to improve the skill. The naming decision itself lives in
[`coining-neologisms-report.md`](coining-neologisms-report.md); this report is
about the *process*, not the result.

## How each skill step actually performed

| Skill step | How it was used | Useful? | Friction |
|:---|:---|:---:|:---|
| 1 — Frame | Extracted the "relational structure" of the concept | ◑ partial | First framing was a *feature* ("handoff"), not the core. No forcing function for completeness. |
| 2 — Mine | Gathered root families across languages | ✅ strong | The "don't default to Greek/Latin" rule has no teeth — I defaulted anyway. No diversity requirement. |
| 3 — Configure | Design-dimension table + mapping-fidelity selector | ✅ strong | The single best idea in the skill; "does the relational structure survive transfer?" drove every ranking. |
| 4 — Forge | Produced candidates + morphological family | ✅ strong | Worked once the frame was right. |
| 5 — Validate | Collision / PATH / crates.io / baggage checks | ✅ strong | Only run at the very end for the finalist; cheap checks could pre-filter earlier. |
| Output contract | 7-section report | ✅ strong | Clean, composable deliverable. |
| Scope discipline | "a beautiful word buried in an essay" | ◑ partial | Accurate warning, but I still needed it — the pull is real. |

## Actual process vs. the skill's linear model

The skill presents a linear 5-step pipeline. What actually produced a good name
was an **iterative co-design loop driven by stakeholder challenges** — the linear
model under-describes the real shape:

```mermaid
flowchart TD
    F1[Frame v1: "handoff between two agents"] --> M1[Mine: Greek/Sanskrit]
    M1 --> P1[Propose: diadoche...]
    P1 --> C1{PI: "why Greek/Sanskrit?"}
    C1 -->|re-frame| M2[Mine wider: + Japanese, Arabic]
    M2 --> P2[Propose: tsugi / wakala]
    P2 --> C2{PI: "you anchored on ONE artifact"}
    C2 -->|read whole system| F2[Frame v2: delegated faithful agency]
    F2 --> M3[Fan-out: 6 world-language regions in parallel]
    M3 --> P3[Scorecard: umbod wins]
    P3 --> D[Decide: umbod]
```

Two of the three iterations were triggered by the *stakeholder*, not the skill.
The skill has no checkpoint that would have caught either failure earlier.

## Wins (carry forward)

- **Morphological-family mining is the right core idea.** Adapting existing root
  systems beat invention-from-scratch decisively; every viable candidate came
  from a real root family.
- **Mapping-fidelity as the overriding selector** (Step 3) is the skill's best
  asset. It converted a taste argument into an auditable ranking.
- **The fan-out mine** (6 parallel region agents, shared rubric) was the single
  highest-leverage technique — it surfaced `umbod`, `qepu`, `kamay`, `enderase`,
  `shaliaḥ` that no single-threaded search would have, and revealed *convergence*
  (independent traditions naming the same relation), which is strong evidence the
  concept was finally well-located.
- **Step 5 validation caught real issues**: the crystallography collision on
  `diadochy`, and the PATH/crates.io availability of `umbod`.

## Pain Points

- **Thin concept mapping passed unchallenged by the skill.** Two iterations were
  burned naming a *feature* (the handoff artifact) before reading the full system
  surface. The skill trusts the framing that "arrives with the request."
- **The Greek/Latin reflex won round 1** despite the skill's explicit prohibition.
  A one-line warning is no match for a strong prior.
- **The most effective technique (fan-out) was improvised**, not prescribed. The
  skill mentions concurrency in a parenthetical, with no partition or rubric.
- **The decision artifact (scorecard) was invented**, not prescribed. The skill's
  "Candidates" section asks for prose gains/losses, which is weaker than a
  candidate × relational-axes matrix.
- **Ergonomics under-weighted for an identifier target.** The user ultimately
  cared a lot about CLI length/pronounceability/collision; the skill treats
  orthographic safety as one dimension among many, not a weighted column.

## Root Causes

- **No completeness gate in Step 1.** "Extract the relational structure" does not
  force enumerating everything the target instruments, nor distinguishing the
  *core relation* from a *feature*. For a rich system the first framing is almost
  always a feature.
- **No structural diversity requirement in Step 2.** A prohibition without a
  forcing function loses to the model's classical-roots prior.
- **Parallel mining is a note, not a designed pattern**, so it depends on the
  operator thinking of it.

## Next-Cycle Changes (concrete edits to `/coining-neologisms`)

**Instruction changes**
1. Add a **Concept-Completeness Gate** to Step 1: enumerate everything the target
   instruments; write the unifying core relation in one sentence; explicitly
   assert "this is the core, not a feature." Recommend confirming the mapping with
   the stakeholder *before* mining (a wrong frame wastes the whole mine — it did,
   twice).
2. Add a **diversity requirement** to Step 2: produce candidates from ≥3 language
   families incl. ≥1 non-Indo-European *before* any ranking, with an explicit
   self-check: "did I reach for Greek/Latin first? Re-mine."
3. Add **ergonomics + collision as named scorecard columns** when the target is a
   software identifier; run the cheap PATH/registry collision check as a
   *pre-filter* during mining, not only at Step 5.

**Workflow changes**
4. Promote **fan-out mining to a first-class pattern**: ship a ready region
   partition (E/SE Asian; S/Central Asian; African; Indigenous American + Pacific;
   non-classical European + Uralic/Caucasian/Celtic/Basque; Semitic/Near-Eastern)
   and a per-agent output contract (headword + script, morpheme breakdown *with
   source URL*, the relational-axis scorecard, baggage, ergonomics, exemplar,
   confidence flag). Add the **convergence heuristic**: when independent families
   name the same relation, the concept is well-located.
5. Model the process as **iterative co-design**, not linear: an explicit
   "re-frame on stakeholder challenge" loop, with the concept-mapping checkpoint
   as the cheapest place to catch a bad frame.

**Output/format changes**
6. Prescribe the **scorecard** (candidate × the concept's own relational axes +
   ergonomics + baggage; ✓✓/✓/—; mapping-fidelity as primary sort) as the
   Candidates-section format, replacing prose-only gains/losses.

## Artifacts to Preserve

- [`coining-neologisms-report.md`](coining-neologisms-report.md) — the decision
  record (concept mapping, six-region sources, scorecard, recommendation).
- The **6-region fan-out partition + per-agent prompt contract** used here — a
  reusable mining harness; the single most transferable output of this cycle.
- The **relational-axis scorecard** as a format template.

## Open Questions

- Should the mining step formally compose with a sub-agent fan-out harness
  (a workflow) rather than being run ad hoc?
- How should ergonomics be weighted against mapping-fidelity across target types
  (research-paper term vs. CLI/identifier vs. brand)? A register-driven weighting
  profile would make the scorecard sort principled rather than per-case.
