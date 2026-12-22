//! Library surface for the `umbod` crate.
//!
//! Exposes the protocol-pure modules (state machine, content-hash
//! predicates, frontmatter schema) so integration tests under `tests/` can
//! exercise them without spawning the binary. The binary itself is built
//! from `main.rs` and its own private module tree; this `lib.rs` only
//! re-points to the same source files via `#[path]` so there is exactly
//! one source of truth per module.

#[path = "state.rs"]
pub mod state;

/// Shared path-validation helpers (`absolutize`, `require_existing_dir`)
/// consumed by `crate::config` and `crate::commands::discover`'s
/// cwd-join logic. See `src/paths.rs`.
#[path = "paths.rs"]
pub mod paths;

/// Shared atomic-write primitive extracted from
/// [`state::write_status`]'s temp-file + rename recipe. See
/// `src/fs_util.rs`.
#[path = "fs_util.rs"]
pub mod fs_util;

/// Cross-project registry (`~/.config/umbod/projects.toml`): config-dir
/// resolution and typed load/save. See `src/config.rs`.
#[path = "config.rs"]
pub mod config;

#[path = "topics.rs"]
pub mod topics;

/// The INBOX model: the one parser, renderer, digest, key mint and
/// mutation surface for `INBOX.md`. See `src/inbox.rs`.
#[path = "inbox.rs"]
pub mod inbox;

/// One implementation per topic/id resolution axis, consumed by
/// `umbod ask`/`answer`/`questions` for pattern-based topic/id
/// resolution and `-t`-optional topic inference. See `src/matcher.rs`
/// module docs.
#[path = "matcher.rs"]
pub mod matcher;

/// Shared read-only topic-selection predicate consumed by
/// `topics::select_next_topic` and `commands::pi::next`. See
/// `src/selection.rs` module docs.
#[path = "selection.rs"]
pub mod selection;

#[path = "questions.rs"]
pub mod questions;

#[path = "git_ops.rs"]
pub mod git_ops;

/// `.gitignore` helper that writes the umbod-managed `.umbod/` rule
/// inside a sentinel-bracketed block. See `src/gitignore.rs`.
#[path = "gitignore.rs"]
pub mod gitignore;

#[path = "cycles.rs"]
pub mod cycles;

#[path = "cli.rs"]
pub mod cli;

#[path = "validate.rs"]
pub mod validate;

/// Subcommand handlers, re-exposed at the library level so integration
/// tests under `tests/` can invoke them directly without spawning the
/// binary. See `src/commands/mod.rs` for the audience-grouped layout.
#[path = "commands/mod.rs"]
pub mod commands;

/// Cross-cutting UX helpers (colour, JSON envelopes, error taxonomy,
/// glyph constants). Re-exposed at the library level so integration
/// tests in `tests/ux_*.rs` can call the public surface directly.
#[path = "ux/mod.rs"]
pub mod ux;

/// Cross-skill integration glue (subprocess adapters for sibling
/// skills like `managing-roadmaps`). See `src/integration/mod.rs`.
#[path = "integration/mod.rs"]
pub mod integration;

/// Centralised Conventional Commits message formatting for
/// `umbod`-authored commits. Every commit produced by `umbod` flows
/// through [`commits::format_message`].
#[path = "commits.rs"]
pub mod commits;

/// Commit-author identity resolution — the single source of role-aware
/// `pi_signature` / `agent_signature` resolution for every
/// `umbod`-authored commit. Re-exposed so integration tests can assert on
/// the resolution precedence directly.
#[path = "identity.rs"]
pub mod identity;
