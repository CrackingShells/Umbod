# umbod-rename — reports

Reports covering the rename of the project `working-async` / `wkas` → **umbod**.

## Documents

| Round | Document | Type | Status |
|:---|:---|:---|:---|
| — | [coining-neologisms-report.md](coining-neologisms-report.md) | coining decision record (`/coining-neologisms` output) | current |
| 00 | [00-coining_skill_kt_v0.md](00-coining_skill_kt_v0.md) | knowledge-transfer — improving the `/coining-neologisms` skill | superseded by v1 |
| 01 | [01-coining_skill_kt_v1.md](01-coining_skill_kt_v1.md) | knowledge-transfer (v1) — foregrounds that autonomy was not achieved without human redirection | latest |

## Status

The rename shipped in commit `b616d0f` (crate + binary + skills + docs); the four
`wkas`-managed repos were migrated to `umbod` and the one-shot
`migrating-to-umbod` skill was retired. Leaf-task specs for the campaign live in
`__roadmap__/umbod-rename/`.

The KT report's headline (round 01, v1): **the `/coining-neologisms` skill did
not reach an acceptable name autonomously** — the human PI had to redirect three
times (two were corrective), and without those the run would have shipped a worse
name with full confidence. The proposed edits are the forcing functions whose
absence required a human: concept-completeness gate, language-diversity
requirement, first-class fan-out mining, an autonomous self-critique step,
prescribed scorecard, identifier-ergonomics weighting. Not yet applied to the
skill.
