# Aggregate views show broken topics as rows — Notice (v0)

Date: 2026-10-18

---
type: notice
title: status/questions/list render a broken topic as an `invalid` row instead of failing
tag: improvement
effort: M
reversibility: moderate (adds JSON fields to three views)
evidence: verified
spotted-during: v0.11.0 planning (repair retirement audit, round 07 findings)
date: 2026-10-18
status: open
---

## TL;DR
- One broken STATUS.md should not hide every other topic from dashboards.
- v0.11.0 isolates single-topic commands and `next`; aggregates were cut for scope.
- JSON schema change across `status`, `questions` digest, `list` health.

## Context
v0.11.0 (`__roadmap__/umbod-v0-11-0-no-repair/per_topic_isolation`) makes single-slug commands load
only their own topic and lets `next` list a broken topic as excluded (existing `excluded_reason`
field). `status`, the `questions` digest and project-level `list` still fail as a whole with E_SCHEMA.

## Scope Delta
- `StatusRowView` gains `state: "invalid"` + `error`; renderer must not fall back to `Active` (`status.rs` `unwrap_or`).
- `questions` digest row for a topic whose QUESTIONS.md or STATUS.md is unreadable.
- `list` counts broken topics in the project row instead of marking the project `Unreadable`.
- Keep exit 2 when any topic is invalid (pinned: `cmd_questions.rs:152`, `cmd_dashboard.rs:543`, `e2e/08_exit_codes.sh:108`).
- Regenerate docs/cli.md JSON examples.

## Accept / Decline

| | Accept | Decline |
|---|---|---|
| **Benefit** | PI sees every healthy topic while one is broken | no schema churn |
| **Cost** | JSON schema addition, renderer special-casing, golden updates | dashboards stay all-or-nothing |

## If Accepted — Next Step
Open a v0.12.0 leaf reusing `topics::enumerate_topics_lenient` from v0.11.0.

## If Declined — Next Step
Document in docs/cli.md that aggregate views fail as a whole on any malformed topic.
