# ref_wkas_cli

**Goal**: Author `references/wkas-cli.md` — full command reference for the `wkas` CLI, role-tagged (PI vs LLM vs Shared), with synopsis, flags, exit codes, and examples per command.
**Pre-conditions**:
- [ ] Branch `task/ref-wkas-cli` from `milestone/working-async-skill`
- [ ] `skill_md` leaf scaffolded references directory
**Success Gates**:
- ✅ `references/wkas-cli.md` exists, ~300–500 lines (overshoot OK; 24 commands fit better near 800)
- ✅ All 24 commands documented with: synopsis, flags, behavior, exit codes, role tag (PI / LLM / Shared), one or two short examples. *"Shared" is a tag, not a sixth audience bucket — clap's `next_help_heading` groups by the five primary audience buckets; commands that are also LLM-callable (e.g. `validate`, `log`, `search-reports`, `questions`) carry the Shared tag in the quick-reference table.*
- ✅ Top of doc has a quick-reference table grouped by audience, with a Shared column tag for commands intended for both
- ✅ Cross-links to `cycle-protocol.md`, `folder-spec.md`, `git-discipline.md` where commands invoke those concepts
- ✅ Documents global flags (`--no-color`, `--json`)
**References**: [R01 §wkas CLI / §PI-facing commands / §LLM-facing commands](../../../../.claude/plans/yeah-but-i-told-sequential-whale.md)

---

## Step 1: Author wkas-cli.md

**Goal**: Write the command reference.

**Implementation Logic**:
1. Top section — quick-reference table:
   | Command | Audience | Purpose |
   |---|---|---|
   | (one row per command, 16 rows) |
2. Then per-command sections, grouped by audience:
   - **PI lifecycle**: `init`, `pause`, `resume`, `reopen`, `close`, `priority`
   - **PI read**: `status`, `show`, `asks`, `next`, `validate`, `repair`, `log`, `search-reports`, `questions`
   - **PI signaling**: `ack`, `inbox`
   - **LLM cycle**: `wake`, `diff`, `begin-cycle`, `finish-cycle`, `abort-cycle`
   - **LLM signaling**: `ask`, `inbox-ack`
3. Per-command shape:
   ```
   ### `wkas <name>` — <one-line summary>
   **Audience**: PI | LLM | Shared
   **Synopsis**: `wkas <name> [flags] <args>`
   **Behavior**: <2–4 sentences; what it does, what state it touches>
   **Flags**:
     - `--<flag>`: <meaning>
   **Exit codes**:
     - 0: success
     - <n>: <specific failure mode>
   **Examples**:
     ```bash
     $ wkas <name> ...
     <expected output>
     ```
   **See also**: <cross-links>
   ```
4. Global flags section: `--no-color`, `--json`, `--force-hook`, `--version`, `--help`. Note that `--no-color` and `--json` apply to read commands; mutating commands always print a one-line summary regardless.
5. Exit code policy: 0 = success; 1 = generic error (validation failure, refusal, illegal transition); 2 = no eligible topic (for `wake`); 3 = concurrent edit detected (for `finish-cycle`); 4 = orphan cycle without `--resume`/`--abort-prior` (for `begin-cycle`); 5+ reserved.

**Deliverables**: `skills/working-async/references/wkas-cli.md` (~300–500 lines).
**Consistency Checks**: `test $(grep -c '^### ' skills/working-async/references/wkas-cli.md) -eq 16` (expected: PASS)
**Commit**: `feat(working-async): write wkas-cli command reference`
