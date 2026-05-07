//! Integration tests for `wkas init` (Step 1 of cmd-pi-lifecycle).
//!
//! Each test creates an isolated temp git repo, calls
//! [`wkas::commands::pi::init::run_init`] directly (no binary spawn),
//! and asserts on the on-disk + git outcome.

use std::fs;
use std::path::Path;
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use wkas::commands::pi::init::run_init;
use wkas::git_ops::HOOK_SENTINEL;

/// Initialise a fresh repo at `dir` with one `main` commit.
fn init_repo_with_main_commit(dir: &Path) -> Repository {
    let repo = Repository::init(dir).expect("init");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "wkas-test").unwrap();
        cfg.set_str("user.email", "wkas-test@invalid.local").unwrap();
    }
    fs::write(dir.join("README.md"), "init\n").unwrap();
    {
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("README.md")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("wkas-test", "wkas-test@invalid.local").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[]).unwrap();
    }
    let current_name: Option<String> = {
        let head = repo.head().unwrap();
        head.shorthand().map(str::to_owned)
    };
    if let Some(name) = current_name {
        if name != "main" {
            let mut branch = repo.find_branch(&name, git2::BranchType::Local).unwrap();
            branch.rename("main", false).unwrap();
            repo.set_head("refs/heads/main").unwrap();
        }
    }
    repo
}

fn git_cli_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

#[test]
fn cmd_init_happy_path_writes_templates_and_commits() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());

    run_init("my-topic", dir.path(), false).expect("init must succeed");

    // Worktree was created.
    // Compile-fix: amendment A1 dropped `worktree_path` from `git_ops`.
    // Inline the pre-A1 path computation; runtime-correctness of these
    // tests is fixed in the P3 update_tests leaf.
    let wt = dir.path().join(".wkas").join("worktrees").join("my-topic");
    assert!(wt.is_dir(), "worktree dir should exist at {}", wt.display());

    // Four template files exist inside the worktree's __threads__/<slug>/.
    let topic_root = wt.join("__threads__").join("my-topic");
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        assert!(
            topic_root.join(name).is_file(),
            "missing template `{name}` under {}",
            topic_root.display()
        );
    }

    // STATUS.md has the expected frontmatter defaults.
    let status_body = fs::read_to_string(topic_root.join("STATUS.md")).unwrap();
    assert!(status_body.contains("topic: my-topic"));
    assert!(status_body.contains("state: active"));
    assert!(status_body.contains("priority: normal"));
    assert!(status_body.contains("review_cadence: per-cycle"));
    assert!(status_body.contains("stall_threshold: 3"));

    // Pre-commit hook is installed in the main repo's hooks dir with the sentinel.
    let hook = dir.path().join(".git").join("hooks").join("pre-commit");
    let hook_body = fs::read_to_string(&hook).unwrap();
    assert!(hook_body.contains(HOOK_SENTINEL));
    assert!(hook_body.contains("wkas validate"));

    // .gitignore contains the worktrees entry.
    let gi = fs::read_to_string(dir.path().join(".gitignore")).unwrap();
    assert!(gi.contains(".wkas/worktrees/"));

    // The worktree's HEAD points at topic/my-topic and has a single
    // commit with the expected message.
    let wt_repo = Repository::open(&wt).unwrap();
    let head = wt_repo.head().unwrap();
    assert_eq!(head.shorthand(), Some("topic/my-topic"));
    let head_commit = head.peel_to_commit().unwrap();
    let msg = head_commit.message().unwrap_or("");
    assert_eq!(msg.trim(), "feat(my-topic): scaffold topic");
}

#[test]
fn cmd_init_rejects_invalid_slug_uppercase() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    let err = run_init("BadSlug", dir.path(), false).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("invalid topic slug"), "unexpected msg: {msg}");
}

#[test]
fn cmd_init_rejects_invalid_slug_leading_digit() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    let err = run_init("9topic", dir.path(), false).unwrap_err();
    assert!(err.to_string().contains("invalid topic slug"));
}

#[test]
fn cmd_init_rejects_invalid_slug_empty() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    let err = run_init("", dir.path(), false).unwrap_err();
    assert!(err.to_string().contains("invalid topic slug"));
}

#[test]
fn cmd_init_rejects_invalid_slug_with_spaces() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    let err = run_init("bad slug", dir.path(), false).unwrap_err();
    assert!(err.to_string().contains("invalid topic slug"));
}

#[test]
fn cmd_init_rejects_collision_with_existing_topic() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());

    // Pre-create a topic dir under __threads__ in the MAIN working tree.
    let main_topic_dir = dir.path().join("__threads__").join("dup");
    fs::create_dir_all(&main_topic_dir).unwrap();

    let err = run_init("dup", dir.path(), false).unwrap_err();
    assert!(
        err.to_string().contains("already exists"),
        "unexpected msg: {err}"
    );
}

#[test]
fn cmd_init_rejects_dirty_main_working_tree() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());

    // Dirty the tracked README in the main working tree.
    fs::write(dir.path().join("README.md"), "modified\n").unwrap();

    let err = run_init("topic-x", dir.path(), false).unwrap_err();
    let s = err.to_string();
    assert!(
        s.contains("uncommitted") || s.contains("dirty") || s.contains("commit or stash"),
        "expected dirty-tree error, got: {s}"
    );
}

#[test]
fn cmd_init_rejects_existing_topic_branch() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());

    // Manually create the branch first.
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("topic/existing", &head_commit, false).unwrap();

    let err = run_init("existing", dir.path(), false).unwrap_err();
    assert!(
        err.to_string().contains("already exists"),
        "unexpected msg: {err}"
    );
}

#[test]
fn cmd_init_is_idempotent_for_hook_across_topics() {
    if !git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());

    run_init("topic-a", dir.path(), false).expect("first init");

    // Hook installed once.
    let hook = dir.path().join(".git").join("hooks").join("pre-commit");
    let body_a = fs::read_to_string(&hook).unwrap();
    assert!(body_a.contains(HOOK_SENTINEL));

    run_init("topic-b", dir.path(), false).expect("second init");

    let body_b = fs::read_to_string(&hook).unwrap();
    assert_eq!(body_a, body_b, "hook must not be rewritten on second init");
}
