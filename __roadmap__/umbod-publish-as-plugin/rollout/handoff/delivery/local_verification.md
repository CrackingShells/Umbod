# Local Verification

**Goal**: The integrated branch is proven, by a machine and by an independent reader, to satisfy every campaign gate that can be checked before the pull request.
**Pre-conditions**:
- [ ] `policy_docs` merged into the milestone branch; working tree clean
- [ ] `cargo`, `python3`, `claude`, `gh` available; `git-cliff` 2.13.1
**Success Gates**:
- ⬜ `bash tools/plugin_install_check.sh` exits 0 and leaves no marketplace, plugin or scratch directory behind
- ⬜ `cargo test --locked`, `cargo run --example regen_docs -- --check`, `python3 tools/check_plugin.py --root . --spec plugin.spec.json` and `claude plugin validate .claude-plugin/plugin.json` all pass on the integrated HEAD
- ⬜ An independent read-only verifier returned a findings list in which every item has a reproduction, or states what it ran and why it failed to break the change
- ⬜ Every confirmed finding is fixed on the branch or recorded in the campaign Gotchas as accepted, with the reason
**References**: [R01 §"Verification checklist"](/Users/hacker/.copilot/session-state/ca5079a0-dc5f-43c4-8304-fbd01855765c/plan.md); campaign Gotchas §DELEGATION

## Step 1: Check the plugin installs from a scratch marketplace
**Goal**: Make the install-path claim repeatable instead of a one-off manual experiment.
**Implementation Logic**:
`tools/plugin_install_check.sh` (POSIX shell, `set -eu`, one `trap` that removes everything it created): copy the tree into a temp dir excluding `.git`, `target` and `node_modules`; write a throwaway `.claude-plugin/marketplace.json` whose `name` is unique (`umbod-scratch-$$`) and whose single entry sources `./`; `claude plugin marketplace add <dir>`; `claude plugin install umbod@<name>`; assert `claude plugin list` names it; then remove the plugin and the marketplace. Exits non-zero with the failing command's output if any step fails. This is the only check that exercises the marketplace install path, which fails on shapes that `claude plugin validate` accepts.
**Deliverables**: `tools/plugin_install_check.sh` — the script; its output recorded in this leaf
**Consistency Checks**: `bash tools/plugin_install_check.sh && [ -z "$(claude plugin marketplace list 2>/dev/null | grep umbod-scratch)" ]` (expected: PASS)
**Commit**: `test(plugin): check the plugin installs from a scratch marketplace`

## Step 2: Record the integrated verification
**Goal**: One honest record of what passed, what was attacked and what remains unverifiable on this machine.
**Implementation Logic**:
Run every campaign gate on the milestone tip and paste each command with its observed result into this leaf: `cargo test --locked`, `cargo build --release && cargo run --example regen_docs -- --check`, `python3 tools/check_plugin.py --root . --spec plugin.spec.json`, `claude plugin validate .claude-plugin/plugin.json`, `tools/plugin_install_check.sh`, `python3 tools/release.py --dry-run`, and `make -n` for each target. Then dispatch one read-only verifier (`customendpoint/RiVault/RiVault/Reasoning-Large`, effort `max`) with the campaign README and this leaf: it must attack the hub-mode claim (is any marketplace file written?), the version agreement across `Cargo.toml`, `Cargo.lock` and both manifests, the release script's guards (dirty tree, existing tag, non-`main` checkout), the hook's fail-open path, and every document claim that can be checked by a command. Instruct it to assume something is wrong. Fix confirmed findings as typed commits on the branch; record accepted risks in the campaign Gotchas with the reason. Close the leaf with the verdicts.
**Deliverables**: this leaf — a verification table (command, observed, verdict) and the verifier's findings; the campaign Progress row
**Consistency Checks**: `grep -q 'integrated verification' local_verification.md && python3 tools/release.py --dry-run >/dev/null` (expected: PASS)
**Commit**: `rdm(umbod-publish-as-plugin): record the integrated verification`
