//! Branch/state-mutation fixtures, plus the one reconciled-by-parameter
//! family (`write_gitignore`).

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::init::run_init;
use umbod::state::{parse_status, write_status, TopicState};
use umbod::ux::color::ColorConfig;

use super::repo::{git_cli_available, init_repo_with_main_commit};

/// Force `slug`'s `STATUS.md` under `worktree` to `target` state,
/// bypassing the FSM. Used to arrange a topic in a state the normal
/// transition path would refuse to produce directly.
pub fn force_state(worktree: &Path, slug: &str, target: TopicState) {
    let status_path = worktree.join("__threads__").join(slug).join("STATUS.md");
    let (mut fm, body) = parse_status(&status_path).expect("parse STATUS");
    fm.state = target;
    write_status(&status_path, &fm, &body).expect("write STATUS");
}

/// Run real `umbod init` for `slug` inside a fresh tempdir-backed repo
/// and return the tempdir (kept alive by the caller) plus the project
/// root. Returns `None` (and prints a skip notice) when the `git` CLI
/// is not on `PATH`, since `run_init` shells out to it.
///
/// Composite fixture: built from [`git_cli_available`] and
/// [`init_repo_with_main_commit`], so it only makes sense once both
/// primitives already live here.
pub fn arrange_topic(slug: &str) -> Option<(tempfile::TempDir, PathBuf)> {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return None;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    run_init(slug, dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init");
    let project_root = dir.path().to_path_buf();
    Some((dir, project_root))
}

/// Write `.gitignore` at `root`: the umbod-managed `.umbod/` rule,
/// followed by one line per entry in `extra_lines`.
///
/// Reconciles the two-shape divergence found across call sites:
/// `cmd_finish_cycle.rs` and `worklog_inplace.rs` both wrote
/// `.umbod/`, `wl.md`, `draft.md` (call as
/// `write_gitignore(root, &["wl.md", "draft.md"])`); `cmd_next_begin_flow.rs`
/// wrote only `.umbod/` (call as `write_gitignore(root, &[])`). The
/// `wl.md` entry is load-bearing: `cmd_finish_cycle.rs`'s
/// `finish_cycle_allows_gitignored_files` writes a `wl.md` at the
/// project root and asserts the L3 gate exempts it because it is
/// gitignored — dropping that line here would silently defang that
/// test rather than turning it red.
pub fn write_gitignore(root: &Path, extra_lines: &[&str]) {
    let mut body = String::from(".umbod/\n");
    for line in extra_lines {
        body.push_str(line);
        body.push('\n');
    }
    fs::write(root.join(".gitignore"), body).unwrap();
}
