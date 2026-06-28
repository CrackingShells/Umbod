# Coining methodology defect — Knowledge Transfer (v0)

Date: 2026-06-28

Subject: a methodology defect in the `/coining-neologisms` process, exposed by a
post-decision adversarial re-verification of the claims that produced the name
`umbod`. Complements the autonomy-focused KT ([01-coining_skill_kt_v1.md](01-coining_skill_kt_v1.md));
this one is specifically about **claim-verification rigor and false friends**.
The naming decision is unchanged — `umbod` is kept on its verified core meaning
(see [coining-neologisms-report.md](coining-neologisms-report.md)).

## The defect in one line

The coining process **scored candidates on cross-linguistic claims it never
verified against primary sources, and never checked any candidate for a
false-friend/valence-inversion in the target audience's language** — so confident,
plausible, and in places *inverted* claims survived into the decision.

## What was presented confidently vs. what verification found

| Claim as written (original report) | Verified reality | Source |
|---|---|---|
| `umbod`'s *ombudsman* association is "positive (impartial, accountable)" — a self-explaining plus | **Inverted false friend.** Modern English *ombudsman* = an *independent, impartial* complaints-investigator acting *against* an institution — the opposite valence of a *loyal partisan deputy*. "Impartial" is the contradiction, not a virtue. | FJC; Wikipedia *Ombudsman* |
| `wakala` baggage = "mild Islamic-finance" | **Heavy + a hard false friend.** *Al-Wakīl* is one of the 99 Names of God; and Spanish **"wakala" = "yuck/gross"** (variant of *guácala*). | Wiktionary *wakala*; Islamic-Relief |
| `parampara` maps the concept; "*param* (supreme) + *parā* (next)" | **Wrong concept + folk etymology.** Denotes only succession/lineage (no agency); the form is a reduplication of *para* "later," not "supreme." | Monier-Williams; Wiktionary |
| `separ` — *sipar* "shield" is a pleasant resonance | Coincidental homophone, **different root**; and English reads "separ-" as **"separate"** (opposite of entrusting). | Wiktionary; Steingass |
| `kamay` intent-fidelity ✓✓ | Overstated — the verb connotes *self-possessed animating/governing authority* (principal-like); plus appropriation sensitivity. | Salomon; Wiktionary |

`umbod`'s **core meaning** ("authority to act on another's behalf"), by contrast,
**held up** under direct primary-source inspection (Wiktionary *umboð* + Icelandic
government usage, read first-hand). The decision survived; the *supporting
rationale* did not.

## How it was caught — and by whom

```mermaid
flowchart LR
    A[coining report ships<br/>confident scorecard] --> B[rename + 4-repo migration<br/>committed]
    B --> C{{HUMAN: dictionary says<br/>ombudsman is Swedish}}
    C --> D{{HUMAN: ombudsman = independent<br/>watchdog — isn't that inverted?}}
    D --> E[adversarial re-verification:<br/>1 source-quote checker per word]
    E --> F[defect surfaced;<br/>decision re-confirmed]
    style C fill:#fdd
    style D fill:#fdd
```

The defect was **not** caught by the process. It was caught by the human (twice),
*after* code had been committed and four external repos migrated. The re-
verification round (adversarial, primary-source-quote-required, false-friend
lens) only ran because the human demanded it.

## Root causes

1. **No primary-source gate.** Subagent-gathered meanings/etymologies were
   rendered as crisp ✓✓ scorecard cells without a verbatim source behind them.
2. **No false-friend / inversion check.** Nothing in the method asked: *in the
   audience's language, does a cognate/homophone of this word mean something that
   contradicts or embarrasses the concept?* The single check that would have
   caught the headline error was absent.
3. **Confidence not tied to evidence.** The ✓✓/✓/— glyphs encoded interpretation,
   not source-grade — so a hunch and a verified fact looked identical.
4. **Verification ran after commitment, not before.** The cheap checks were done
   only when challenged, after the irreversible-feeling cost (rename + migration)
   was already paid.

## Next-cycle changes to `/coining-neologisms`

1. **Primary-source gate (hard):** every meaning/etymology claim used in ranking
   carries a verbatim quote + URL from a real dictionary/etymological source.
   Unverifiable → flagged and *excluded from scoring*, not silently trusted.
2. **False-friend / inversion check (mandatory, audience-first):** for every
   shortlisted word, check the target audience's language (plus the source
   language and adjacent professional domains) for a cognate/homophone whose
   sense **contradicts, inverts, or embarrasses** the concept. Worked example to
   ship with the skill: `umbod → ombudsman` (loyal deputy vs. independent
   watchdog).
3. **Adversarial verifier pass before recommending:** a fresh checker tasked to
   *refute*, default verdict UNVERIFIED — the in-process substitute for the human
   challenger that this episode required.
4. **Source-graded scorecard:** glyphs must distinguish "verified (quote)" from
   "interpretive judgment," so confidence is legible.
5. **Verify before you commit:** run gates 1–2 on the *finalist* before any
   downstream irreversible action (rename, migration, publication).

## Artifacts to preserve

- The seven per-word adversarial verification verdicts (one per candidate;
  source-quoted) — in this session's task transcripts.
- The re-verification **rubric** (adversarial + primary-source-quote + false-
  friend/inversion lens) — directly reusable as the gate above.
- The corrected candidate understanding (the table in this report).

## Open questions

- Can an in-process adversarial verifier (change #3) substitute for a human
  challenger, given this is now the *second* defect a human caught that the
  process did not (see [01-coining_skill_kt_v1.md](01-coining_skill_kt_v1.md))?
- Should the false-friend check be weighted by audience size (e.g. a Spanish
  "yuck" affects a very large dev population) rather than treated as a binary?
