//! Shared test fixtures for the `umbod` integration-test suite.
//!
//! This is a directory module (`tests/common/mod.rs`), the convention
//! documented by cargo for fixture code shared across `tests/*.rs`
//! files. Unlike a top-level `tests/common.rs`, a `common/mod.rs` is
//! NOT itself collected and compiled as an independent test binary —
//! only files directly under `tests/` (and their own `mod` trees) are.
//! Consumers opt in with a plain `mod common;`; no `#[path]` attribute
//! is used or needed here.
//!
//! Because this module is compiled independently into every consuming
//! test binary (each `tests/*.rs` file is its own crate, and `mod
//! common;` pulls a fresh copy of this tree into each one), any helper
//! a given binary does not call would otherwise trigger `dead_code`
//! warnings specific to that binary — the lint has no visibility into
//! sibling binaries that DO use the helper. `#![allow(dead_code)]`
//! below is required for exactly this reason: without it, `cargo
//! build --tests` prints a `dead_code` warning for every helper not
//! used by every single consumer (confirmed by temporarily removing
//! the attribute — see the leaf report for the observed warning list).
//! `unused_imports` needs the same treatment for the same root cause:
//! the `pub use` re-exports below are each consumed by SOME but not
//! ALL consuming binaries, and the lint is evaluated per binary.
#![allow(dead_code)]
#![allow(unused_imports)]

pub mod branch;
pub mod cleanliness;
pub mod exit_codes;
pub mod repo;
pub mod topic;

pub use branch::{arrange_topic, force_state, write_gitignore};
pub use exit_codes::{expect_invalid_argument, expect_not_found, expect_refused, expect_schema_invalid};
pub use cleanliness::{
    assert_repo_clean_tracked, assert_repo_clean_untracked, assert_unrelated_staged_file_untouched,
};
pub use repo::{commit_workdir, git_cli_available, head_commit_message, init_repo_with_main_commit, umbod_bin};
pub use topic::default_status;
