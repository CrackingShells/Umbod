# Branch-generic checkout primitive

**Goal**: Split `checkout_topic_branch` into a branch-name-generic `checkout_branch` with typed blocks, leaving `checkout_topic_branch`'s public behaviour and refusal wording byte-identical.
**Pre-conditions**:
- [ ] Clean tree on the integration branch; `cargo test` green at baseline
**Success Gates**:
- ⬜ `cargo build && cargo clippy --all-targets` clean
- ⬜ `cargo test --test cmd_begin_cycle` green — `begin-cycle`'s two refusal messages are unchanged
- ⬜ `git_ops::checkout_branch` is `pub` and takes an arbitrary local branch name
**References**: [R01 Location Map](../../__reports__/umbod-cli/01-pi_branch_auto_checkout_v0.md) — why the existing primitive is topic-only and what is safe to reuse

## Step 1: Extract `checkout_branch` and re-express `checkout_topic_branch` on top of it
**Goal**: One safe-checkout implementation, generic over the branch name, with recovery hints owned by callers instead of baked into the primitive.
**Implementation Logic**:
`skills/umbod/scripts/umbod/src/git_ops.rs:155-212` already holds exactly the checkout semantics finish-cycle needs: no-op short-circuit when HEAD is already there, a dirty-tracked-tree gate (`StatusOptions` with `include_untracked(false)`, `include_ignored(false)`), a branch-existence check, and a non-force `CheckoutBuilder::safe()` followed by `set_head`. Only three things are topic-specific — the `format!("topic/{slug}")` on line 156 and the two recovery hints embedded in the refusal strings (`umbod begin-cycle {slug}` on line 181, `umbod init {slug}` on line 193).

Extract the body into `pub fn checkout_branch(repo: &Repository, branch_name: &str) -> Result<Result<(), CheckoutBlock>>`, where `CheckoutBlock` is a new `pub enum { DirtyTree, BranchMissing }`. The nested-`Result` shape is deliberate: it mirrors the module's existing `MergeNoFfResult = Result<MergeOutcome, MergeConflict>` idiom (line 791), so an expected block is data the caller words for itself while a genuine libgit2 failure stays in the outer `anyhow::Error`.

Keep `co.safe()`, not `force()`. Both callers reach this function with a clean tracked tree, and `safe()` is what surfaces residual conflicts rather than clobbering them.

Then reduce `checkout_topic_branch(repo, slug)` to a wrapper: build `format!("topic/{slug}")`, call `checkout_branch`, and map `CheckoutBlock::DirtyTree` and `CheckoutBlock::BranchMissing` onto its two **existing refusal strings, copied verbatim** — including the `UmbodError::Refused` carve-out documented at lines 141-147 (it returns `anyhow::Result` rather than `GitOpsResult` so `main.rs` maps it to `E_REFUSED`/7 instead of `E_INTERNAL`/15). Its signature, its doc comment's error contract, and every byte of user-visible text must survive unchanged; `begin_cycle.rs:162` is the only caller and its tests pin the wording.

Document `CheckoutBlock` and `checkout_branch` in the module's house style: a `# Errors` section naming what lands in the outer `Err` versus the inner one.
**Deliverables**: `skills/umbod/scripts/umbod/src/git_ops.rs` — new `pub enum CheckoutBlock { DirtyTree, BranchMissing }`, new `pub fn checkout_branch(repo: &Repository, branch_name: &str) -> Result<Result<(), CheckoutBlock>>`, rewritten `pub fn checkout_topic_branch(repo: &Repository, slug: &str) -> Result<()>` delegating to it.
**Consistency Checks**: `cargo build && cargo clippy --all-targets && cargo test --test cmd_begin_cycle --test cmd_pi_branch_alignment` (expected: PASS)
**Commit**: `refactor(umbod-git-ops): make the safe-checkout primitive generic over the branch name`
