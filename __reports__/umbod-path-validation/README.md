# umbod Path Validation — Reports

Reports on path-argument validation consistency across the umbod v0.9.0 project-API commands.

## Round 00

- [00-notice_v0.md](00-notice_v0.md) — **notice** · *Align path validation across project-API commands* · **latest** · status: open

## Status
`project --add`/`--reassign` accept non-existent paths silently while `discover` validates its path; the global `--directory`/`--project` fail-later downstream. Proposal open to align on the existing typed-error idiom while preserving relative-path support. Awaiting triage (accept/decline/defer).
