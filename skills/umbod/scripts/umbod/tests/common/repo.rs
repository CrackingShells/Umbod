//! Repo-bootstrap fixtures: initialise a fresh repo with a `main`
//! branch and a seed commit, probe `git` CLI availability, read HEAD's
//! commit message, resolve the compiled binary path, and a generic
//! "stage everything + commit" helper.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::{BranchType, Repository};

/// Initialise a fresh repo at `dir` with a `main` branch and one seed
/// commit (`README.md`) so callers have a `HEAD` to build on.
/// Configures `user.name` / `user.email` so libgit2 signature lookups
/// never fall back to the ambient global config (which may be unset in
/// CI sandboxes). If `git` defaulted to `master`, the branch is renamed
/// to `main` so every consuming test starts from a known branch name.
pub fn init_repo_with_main_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "umbod-test").unwrap();
        cfg.set_str("user.email", "umbod-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap();
    }
    let current_name: Option<String> = {
        let head = repo.head().unwrap();
        head.shorthand().map(str::to_owned)
    };
    if let Some(name) = current_name {
        if name != "main" {
            let mut branch = repo.find_branch(&name, BranchType::Local).unwrap();
            branch.rename("main", false).unwrap();
            repo.set_head("refs/heads/main").unwrap();
        }
    }
    repo
}

/// True if a `git` executable is reachable on `PATH`. Several fixtures
/// (and the tests that call them) skip themselves when this is false so
/// the suite still passes in a sandbox without the CLI installed.
pub fn git_cli_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// Read HEAD's commit message (trimmed) at `worktree`.
pub fn head_commit_message(worktree: &Path) -> String {
    let repo = Repository::open(worktree).unwrap();
    let commit = repo.head().unwrap().peel_to_commit().unwrap();
    commit.message().unwrap_or("").trim().to_owned()
}

/// Resolve the path to the `umbod` binary built for this test run.
/// `CARGO_BIN_EXE_umbod` is injected by Cargo for integration tests and
/// points at the freshly-built binary for the current profile, so
/// `cargo test` is self-contained and never runs a stale
/// `target/release/umbod`.
pub fn umbod_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_umbod"))
}

/// Stage every untracked + modified file under the repo at `main_root`
/// and commit them with `summary`, using the ambient `umbod-test`
/// identity. Used to fold ad hoc test-fixture edits (e.g. a freshly
/// scaffolded topic, or a rewritten `.gitignore`) into a durable commit
/// before the command under test runs.
///
/// Not for identity-attribution tests: this always commits as
/// `umbod-test <umbod-test@invalid.local>`. `cmd_identity.rs` needs a
/// caller-supplied identity to test attribution and keeps its own
/// 4-parameter `commit_workdir` for that reason — see the doc comment
/// there.
pub fn commit_workdir(main_root: &Path, summary: &str) {
    let repo = git2::Repository::open(main_root).expect("open repo");
    let mut idx = repo.index().expect("index");
    idx.add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None)
        .expect("add_all");
    idx.write().expect("write index");
    let tree_oid = idx.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_oid).unwrap();
    let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, summary, &tree, &parents)
        .expect("commit");
}
