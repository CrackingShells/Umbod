# Identity module

**Goal**: Introduce role-aware commit-identity resolvers as a self-contained module.
**Pre-conditions**:
- [ ] `cargo build` green on the current tree
**Success Gates**:
- ✅ `cargo test identity::` passes (parse unit test)
- ✅ `cargo build` green with the new module registered and re-exported
**References**: [R01 plan](../../../.claude/plans/it-s-a-session-to-concurrent-naur.md) — identity resolution design

## Step 1: AuthorOverride parsing
**Goal**: Parse a git-style `--author` string and centralize fallback identity constants.
**Implementation Logic**:
Create `src/identity.rs`. Define `pub struct AuthorOverride { pub name: String, pub email: String }` with `pub fn parse(s: &str) -> Result<AuthorOverride, WkasError>` accepting `"A U Thor <author@example.com>"` (trim, split on the last `<`, strip trailing `>`, both parts non-empty), returning `WkasError::InvalidArgument` on malformed input. Add `const FALLBACK_NAME: &str = env!("CARGO_PKG_NAME")` and `const FALLBACK_EMAIL: &str = "wkas@invalid.local"`. Add a `#[cfg(test)]` module covering a valid string, a missing-angle-bracket string, and an empty-name string.
**Deliverables**: `src/identity.rs` (`AuthorOverride`, `AuthorOverride::parse`, `FALLBACK_NAME`, `FALLBACK_EMAIL`, `#[cfg(test)] mod tests`)
**Consistency Checks**: `cargo test identity::tests` (expected: PASS)
**Commit**: `feat(wkas-commit-identity): add AuthorOverride parsing`

## Step 2: Role-aware signature resolvers
**Goal**: Resolve PI and agent signatures with the locked precedence chains.
**Implementation Logic**:
Add `pub fn pi_signature(repo: &Repository, over: Option<&AuthorOverride>) -> Result<Signature<'static>>` resolving `over` → git config `user.name`+`user.email` (both required, else skip) → synthetic `FALLBACK_*`. Add `pub fn agent_signature(repo, over)` resolving `over` → git config `wkas.agent.name`+`wkas.agent.email` → synthetic `FALLBACK_*` — never falling back to `user.*`. Factor a private `config_pair(repo, name_key, email_key) -> Option<(String,String)>` (both-or-nothing) and a private `synthetic() -> Result<Signature<'static>>`. Register `mod identity;` and re-export the public items from `src/lib.rs` so integration tests can reach them.
**Deliverables**: `src/identity.rs` (`pi_signature`, `agent_signature`, `config_pair`, `synthetic`), `src/lib.rs` (`mod identity;` + re-export)
**Consistency Checks**: `cargo build` (expected: PASS)
**Commit**: `feat(wkas-commit-identity): add role-aware signature resolvers`
