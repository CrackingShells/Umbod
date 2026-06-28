# umbod-rename — reports

Reports covering the rename of the project `working-async` / `wkas` → **umbod**.

## Documents

| Round | Document | Type | Status |
|:---|:---|:---|:---|
| — | [coining-neologisms-report.md](coining-neologisms-report.md) | coining decision record (`/coining-neologisms` output) | current |
| 00 | [00-coining_skill_kt_v0.md](00-coining_skill_kt_v0.md) | knowledge-transfer — improving the `/coining-neologisms` skill | superseded by v1 |
| 01 | [01-coining_skill_kt_v1.md](01-coining_skill_kt_v1.md) | knowledge-transfer (v1) — foregrounds that autonomy was not achieved without human redirection | latest (autonomy) |
| 02 | [02-coining_methodology_defect_kt_v0.md](02-coining_methodology_defect_kt_v0.md) | knowledge-transfer — methodology defect: no primary-source gate, no false-friend check | latest (methodology) |

## Status

The rename shipped in commit `b616d0f` (crate + binary + skills + docs); the four
`wkas`-managed repos were migrated to `umbod` and the one-shot
`migrating-to-umbod` skill was retired. Leaf-task specs for the campaign live in
`__roadmap__/umbod-rename/`.

**Decision: `umbod` is kept**, on its verified Old Norse meaning ("mandate /
authority to act on someone's behalf"), confirmed against the dictionary and
Icelandic government usage. A post-decision adversarial re-verification of every
candidate claim was run; it confirmed `umbod`'s core meaning and corrected
several secondary claims from the first pass. The naming decision and the
project-facing docs stand on the verified meaning alone.

The KT reports capture two distinct lessons, neither yet applied to the skill:
- **Round 01 (autonomy):** the `/coining-neologisms` skill did not reach an
  acceptable name autonomously — the human PI had to redirect three times (two
  corrective). Fixes: concept-completeness gate, language-diversity requirement,
  first-class fan-out mining, an autonomous self-critique step, prescribed
  scorecard, identifier-ergonomics weighting.
- **Round 02 (methodology defect):** the process scored cross-linguistic claims
  without primary-source verification and never ran a false-friend / valence-
  inversion check — so confident, sometimes inverted claims survived into the
  decision. Fixes: a hard primary-source gate, a mandatory false-friend check,
  an adversarial verifier pass, a source-graded scorecard, and verifying the
  finalist *before* any irreversible downstream action.
