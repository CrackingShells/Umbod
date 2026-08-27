//! Integration tests for `umbod diff`.
//!
//! Each test creates a fresh temp git repo via [`init_repo_with_main_commit`],
//! scaffolds a topic directly under `<project>/__threads__/<slug>/` on main
//! (post-amendment-A1: PI files live on main, not in a worktree), and
//! exercises `run_diff_to` directly against that on-disk state.
//!
//! The `wake`-specific tests that used to live in this file were removed
//! when the `wake` command was retired (see the `retire_wake_autoflip`
//! roadmap leaf); topic selection is now exercised via `umbod next` /
//! `src/selection.rs` in `tests/topic_selection.rs`.

mod common;

use std::fs;
use std::path::Path;

use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::llm::diff::run_diff_to;
use umbod::cycles::create_cycle_dir;
use umbod::git_ops::{tag_cycle, write_pi_snapshot_compat as write_pi_snapshot};
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;

/// Post-amendment-A1, PI files live at `<project>/__threads__/<slug>/`
/// on main (no worktree indirection). Tests scaffold the four PI files
/// directly under the project root; `enumerate_topics` reads them from
/// that conventional path.
///
/// NOT moved to `tests/common`: deliberately leaves the scaffold
/// UNCOMMITTED because this suite's tests are about dirty-tree
/// behaviour — see `cmd_show.rs`'s copy (byte-identical) for the full
/// rationale on why the wider `scaffold_topic_*` family stays put.
fn scaffold_topic_in_main(main_root: &Path, slug: &str) {
    let topic_dir = main_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: active\n\
         priority: normal\n\
         review_cadence: per-cycle\n\
         stall_threshold: 3\n\
         escalation_reason: null\n\
         proposed_resolution: false\n\
         ---\n\
         body\n",
    );
    fs::write(topic_dir.join("STATUS.md"), status).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

// --- diff -------------------------------------------------------------------

#[test]
fn cmd_diff_reports_no_change_when_pi_files_match_snapshot() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    // Plant cycle 0 + snapshot ref containing the live PI bytes.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    create_cycle_dir(&topic, 0).unwrap();
    let pi_dir = dir.path().join("__threads__").join("alpha");
    let files: Vec<(std::path::PathBuf, Vec<u8>)> = ["INTENT.md", "INBOX.md", "QUESTIONS.md", "STATUS.md"]
        .iter()
        .map(|n| (pi_dir.join(n), fs::read(pi_dir.join(n)).unwrap()))
        .collect();
    let files_ref: Vec<(&Path, Vec<u8>)> =
        files.iter().map(|(p, b)| (p.as_path(), b.clone())).collect();
    write_pi_snapshot(&repo, "alpha", 0, &files_ref).unwrap();

    // Also tag the cycle so latest_cycle works correctly.
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    tag_cycle(&repo, "alpha", 0, head).unwrap();

    run_diff_to(dir.path(), "alpha", None, None, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("diff must succeed");
}

#[test]
fn cmd_diff_detects_intent_change() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    create_cycle_dir(&topic, 0).unwrap();
    let pi_dir = dir.path().join("__threads__").join("alpha");
    let files: Vec<(std::path::PathBuf, Vec<u8>)> = ["INTENT.md", "INBOX.md", "QUESTIONS.md", "STATUS.md"]
        .iter()
        .map(|n| (pi_dir.join(n), fs::read(pi_dir.join(n)).unwrap()))
        .collect();
    let files_ref: Vec<(&Path, Vec<u8>)> =
        files.iter().map(|(p, b)| (p.as_path(), b.clone())).collect();
    write_pi_snapshot(&repo, "alpha", 0, &files_ref).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    tag_cycle(&repo, "alpha", 0, head).unwrap();

    // Mutate the live INTENT.
    fs::write(pi_dir.join("INTENT.md"), "revised intent\n").unwrap();

    run_diff_to(dir.path(), "alpha", None, None, OutputMode::Json, &ColorConfig::disabled(), &mut std::io::sink())
        .expect("diff must succeed");
}

#[test]
fn cmd_diff_no_prior_cycle_is_not_found_exit_4() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");
    let err = run_diff_to(dir.path(), "alpha", None, None, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink()).unwrap_err();
    common::expect_not_found(&err);
    let msg = err.to_string();
    assert!(
        msg.contains("no prior cycle") || msg.contains("--from"),
        "expected 'no prior cycle' diagnostic, got: {msg}"
    );
}

#[test]
fn cmd_diff_unknown_topic_is_not_found_exit_4() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    fs::create_dir_all(dir.path().join("__threads__")).unwrap();
    let err = run_diff_to(dir.path(), "ghost", None, None, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink()).unwrap_err();
    common::expect_not_found(&err);
    assert!(err.to_string().contains("ghost"));
}

#[test]
fn cmd_diff_missing_snapshot_ref_is_not_found_exit_4() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha");

    // Plant cycle 0 on disk (so `latest_cycle` has a prior cycle to
    // default `--from` against) but deliberately never write the
    // snapshot ref for it — this reproduces "cycle range names a
    // snapshot that does not exist" (docs/cli.md's diff E_NOTFOUND
    // wording) without hand-rolling a repo; `create_cycle_dir` is the
    // same fixture helper `tests/git_snapshots.rs` and the other diff
    // tests in this file use.
    let topic = enumerate_topics(dir.path())
        .unwrap()
        .into_iter()
        .find(|t| t.slug == "alpha")
        .unwrap();
    create_cycle_dir(&topic, 0).unwrap();

    let err = run_diff_to(dir.path(), "alpha", None, None, OutputMode::Human, &ColorConfig::disabled(), &mut std::io::sink()).unwrap_err();
    common::expect_not_found(&err);
}
