# Remote Bootstrap

**Goal**: `CrackingShells/Umbod` exists on GitHub with `main`, all 25 release tags and merge-commit-only settings.
**Pre-conditions**:
- [ ] `gh auth status` shows the active account carrying the `workflow` scope; if it does not, stop and ask the PI rather than pushing
- [ ] `gh repo view CrackingShells/Umbod` fails (the repository is absent)
- [ ] Local `main` is clean and already contains the roadmap-authoring commit; `git tag | wc -l` is 25
**Success Gates**:
- ⬜ `gh repo view CrackingShells/Umbod --json visibility --jq .visibility` is `PUBLIC`
- ⬜ `git ls-remote --tags origin | grep -c 'refs/tags/v'` is at least 25
- ⬜ `gh api repos/CrackingShells/Umbod --jq '[.allow_merge_commit,.allow_squash_merge,.allow_rebase_merge,.merge_commit_title,.merge_commit_message,.delete_branch_on_merge] | @csv'` is `true,false,false,"PR_TITLE","PR_BODY",true`
- ⬜ `git ls-remote --heads origin` lists `main` only
**References**: [R01 §"Phase 1"](/Users/hacker/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md) — repository settings and why only merge commits are allowed

## Step 1: Create the remote, publish the baseline, apply the merge settings
**Goal**: One origin holding exactly `main` and the release tags, configured so every merge is a merge commit whose message is the PR title and body.
**Implementation Logic**:
1. Preflight `gh auth status`. A missing `workflow` scope blocks the campaign here: report it and stop. Never echo or paste a token.
2. `gh repo create CrackingShells/Umbod --public --source . --remote origin --push`.
3. `git push origin --tags`.
4. Set the description ("FSM-governed asynchronous delegated work between a principal and an agent: the umbod CLI, its skill and the setup skill") and the topics (`umbod`, `cli`, `agents`, `workflow`, `rust`) with `gh repo edit`.
5. `gh api -X PATCH repos/CrackingShells/Umbod` with `allow_merge_commit=true`, `allow_squash_merge=false`, `allow_rebase_merge=false`, `merge_commit_title=PR_TITLE`, `merge_commit_message=PR_BODY`, `delete_branch_on_merge=true`, then read the six fields back.
6. `main` stays unprotected: this is the leanest lane, and CI is the backstop. Protection with a GitHub App bypass is recorded in the campaign plan as the thing to revisit when a second maintainer or a publishing pipeline needs it.
7. Record the URL, tag count and settings read-back in the campaign Progress table.
**Deliverables**: remote repository state (no file in this repository changes); the campaign Progress row and the read-back recorded in this leaf
**Consistency Checks**: `gh api repos/CrackingShells/Umbod --jq '.allow_rebase_merge' | grep -qx false` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): record the umbod remote bootstrap`
