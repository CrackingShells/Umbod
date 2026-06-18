# B-4 Description Optimization

**Goal**: Optimize the skill's frontmatter description (last) so it fires on "set up working async in this project" and does not mis-fire as `working-async` (the cycle-runner).
**Pre-conditions**:
- [ ] `install-verify.md` (B-3) is done — behavior is verified and the PI is satisfied with it
- [ ] Branch cut for this leaf from the campaign working branch
**Success Gates**:
- ⬜ The description is third-person, specific, < 1024 chars, and disambiguated from `working-async` [static]
- ⬜ A triggering check confirms the skill fires on "set up working async in this project" and `working-async` does NOT fire for that phrase [behavioral]
**References**: [Approved plan §Development methodology step 7 + §Verification (Track B) 5](/Users/hacker/.claude/plans/the-latest-commit-on-misty-donut.md) — description-last; triggering + non-misfire requirement · [working-async SKILL.md](/Users/hacker/Documents/explore/async_work_style/skills/working-async/SKILL.md) — the description to disambiguate against · [skill-creator] — description-optimization tooling

## Step 1: Optimize and validate the description

**Goal**: Finalize the frontmatter description and confirm triggering behavior.

**Implementation Logic**:
Using the skill-creator description-optimization tooling, rewrite the `working-async-setup` frontmatter `description` to be third-person, specific, and explicitly distinct from `working-async`: this skill bootstraps a project (cold-start interview + scaffold + schedule, then hands off), whereas `working-async` runs FSM cycles. Verify it triggers on "set up working async in this project" and that `working-async` does not fire on that phrase. Done last, per the plan, so the description is tuned against settled behavior rather than a moving target.

**Deliverables**: `skills/working-async-setup/SKILL.md` (optimized frontmatter `description`, < 1024 chars, third-person, disambiguated)
**Consistency Checks**: `python -m scripts.quick_validate skills/working-async-setup && awk '/^description:/{c++} END{exit !(c>=1)}' skills/working-async-setup/SKILL.md` (expected: PASS)
**Commit**: `docs(wkas-async-setup): optimize skill description for triggering and disambiguation`
