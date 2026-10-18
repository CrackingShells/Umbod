//! Integration tests for `umbod init` (post-amendment-A1 semantics).
//!
//! Each test creates an isolated temp git repo, calls
//! [`umbod::commands::pi::init::run_init`] directly (no binary spawn),
//! and asserts on the on-disk + git outcome. The post-A1 contract:
//! files land under `<project_root>/__threads__/<slug>/` on `main`,
//! `topic/<slug>` is created from that scaffold commit, and no
//! worktree directory is created under `<project_root>/.umbod/`.
//!
//! `umbod init` does write a umbod-managed `.umbod/` rule into
//! `<project_root>/.gitignore` so machine-local runtime state under
//! `<topic_root>/.umbod/` (ack marker, stall counter, `cycle.lock`)
//! does not surface as untracked clutter in `git status`. The block
//! is sentinel-bracketed and idempotent across topics; user-authored
//! rules outside the block are preserved verbatim. See the dedicated
//! tests below.

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use git2::BranchType;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::ack::run_ack;
use umbod::commands::pi::init::run_init;
use umbod::git_ops::HOOK_SENTINEL;
use umbod::state::TopicState;
use umbod::topics::{enumerate_topics, select_next_topic, CycleClock, Topic};
use umbod::ux::color::ColorConfig;
use umbod::ux::error::UmbodError;

/// Stub [`CycleClock`] with no recorded cycles — mirrors the fixture in
/// `tests/topic_selection.rs`. `select_next_topic` only consults the clock
/// for its within-tier tiebreak, which this test does not exercise.
#[derive(Default)]
struct StubClock {
    by_slug: HashMap<String, SystemTime>,
}

impl CycleClock for StubClock {
    fn last_cycle_mtime(&self, topic: &Topic) -> Option<SystemTime> {
        self.by_slug.get(&topic.slug).copied()
    }
}

#[test]
fn cmd_init_happy_path_writes_templates_and_commits_on_main() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());

    let gitignore_path = dir.path().join(".gitignore");

    run_init("my-topic", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init must succeed");

    // Four template files exist under the project root's __threads__/<slug>/.
    let topic_root = dir.path().join("__threads__").join("my-topic");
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
    assert!(status_body.contains("state: needs-pi-review"));
    assert!(status_body.contains("priority: normal"));
    assert!(status_body.contains("review_cadence: per-cycle"));
    assert!(status_body.contains("stall_threshold: 3"));

    // HEAD is on `main` and the scaffold commit's tree contains the
    // four PI files at the expected path.
    let head_ref = repo.head().unwrap();
    assert_eq!(head_ref.shorthand(), Some("main"));
    let head_commit = head_ref.peel_to_commit().unwrap();
    let head_tree = head_commit.tree().unwrap();
    let threads_entry = head_tree
        .get_name("__threads__")
        .expect("`__threads__` tree must exist on main");
    let threads_tree = threads_entry
        .to_object(&repo)
        .unwrap()
        .into_tree()
        .expect("`__threads__` must be a tree");
    let topic_entry = threads_tree
        .get_name("my-topic")
        .expect("`my-topic` tree must exist under `__threads__`");
    let topic_tree = topic_entry
        .to_object(&repo)
        .unwrap()
        .into_tree()
        .expect("`my-topic` must be a tree");
    for name in ["STATUS.md", "INTENT.md", "INBOX.md", "QUESTIONS.md"] {
        assert!(
            topic_tree.get_name(name).is_some(),
            "scaffold commit's tree must contain `{name}` under __threads__/my-topic/"
        );
    }

    // The scaffold commit's message is exactly the conventional form.
    let msg = head_commit.message().unwrap_or("");
    assert_eq!(msg.trim(), "feat(my-topic): scaffold topic");

    // `topic/my-topic` exists and points at the same commit as `main`.
    let topic_branch = repo
        .find_branch("topic/my-topic", BranchType::Local)
        .expect("topic/my-topic branch must exist");
    let topic_commit = topic_branch.get().peel_to_commit().unwrap();
    assert_eq!(
        topic_commit.id(),
        head_commit.id(),
        "topic/my-topic must point at the same commit as main HEAD",
    );

    // Pre-commit hook is installed in the main repo's hooks dir with the sentinel.
    let hook = dir.path().join(".git").join("hooks").join("pre-commit");
    let hook_body = fs::read_to_string(&hook).unwrap();
    assert!(hook_body.contains(HOOK_SENTINEL));
    assert!(hook_body.contains("umbod validate"));

    // .gitignore exists, carries the umbod-managed `.umbod/` rule
    // inside the sentinel-bracketed block.
    let gitignore_after = fs::read_to_string(&gitignore_path).expect(".gitignore must exist");
    assert!(
        gitignore_after.contains("\n.umbod/\n") || gitignore_after.starts_with(".umbod/\n"),
        "`.umbod/` rule missing in .gitignore: {gitignore_after}",
    );
    assert!(
        gitignore_after.contains("# >>> umbod-managed (do not edit between these markers) >>>"),
        "opening sentinel missing: {gitignore_after}",
    );
    assert!(
        gitignore_after.contains("# <<< umbod-managed <<<"),
        "closing sentinel missing: {gitignore_after}",
    );

    // Repo must be fully clean, tracked AND untracked, after init: this
    // test's own subject is that `init` plants the `.umbod/` ignore
    // rule, so "no stray files at all" is the meaningful claim here.
    common::assert_repo_clean_untracked(&repo, "cmd_init_happy_path_writes_templates_and_commits_on_main");
}

/// A freshly `init`ed topic starts `needs-pi-review` and is excluded from
/// `select_next_topic` (wake) until the PI runs `umbod ack`, at which point
/// the topic flips to `pi-reviewed` and becomes wake-eligible again.
#[test]
fn init_topic_wake_excluded_until_ack() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    run_init("my-topic", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init must succeed");

    let topics = enumerate_topics(dir.path()).expect("enumerate_topics must succeed");
    let topic = topics
        .iter()
        .find(|t| t.slug == "my-topic")
        .expect("`my-topic` must be enumerated");
    assert_eq!(
        topic.status.state,
        TopicState::NeedsPiReview,
        "a freshly-init'ed topic must start in `needs-pi-review`",
    );

    let clock = StubClock::default();
    assert!(
        select_next_topic(topics, &clock).is_none(),
        "a `needs-pi-review` topic must be wake-excluded",
    );

    run_ack("my-topic", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("ack must succeed");

    let topics_after_ack = enumerate_topics(dir.path()).expect("enumerate_topics must succeed");
    let topic_after_ack = topics_after_ack
        .iter()
        .find(|t| t.slug == "my-topic")
        .expect("`my-topic` must still be enumerated after ack");
    assert_eq!(
        topic_after_ack.status.state,
        TopicState::PiReviewed,
        "`umbod ack` must drive `needs-pi-review` to `pi-reviewed`",
    );

    let clock = StubClock::default();
    let pick = select_next_topic(topics_after_ack, &clock)
        .expect("a `pi-reviewed` topic must be wake-eligible after ack");
    assert_eq!(pick.slug, "my-topic");
}

#[test]
fn cmd_init_writes_umbod_gitignore_rule() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    let gitignore_path = dir.path().join(".gitignore");
    assert!(
        !gitignore_path.exists(),
        "fixture precondition: .gitignore must not exist before init",
    );

    run_init("alpha", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init must succeed");

    let body = fs::read_to_string(&gitignore_path).expect(".gitignore must exist after init");
    let lines: Vec<&str> = body.lines().collect();
    let begin_idx = lines
        .iter()
        .position(|l| l.trim_end() == "# >>> umbod-managed (do not edit between these markers) >>>")
        .expect("opening sentinel must be present");
    let end_idx = lines
        .iter()
        .position(|l| l.trim_end() == "# <<< umbod-managed <<<")
        .expect("closing sentinel must be present");
    assert!(
        end_idx > begin_idx,
        "closing sentinel must follow opening sentinel",
    );
    let inside: Vec<&&str> = lines[(begin_idx + 1)..end_idx].iter().collect();
    assert!(
        inside.iter().any(|l| l.trim_end() == ".umbod/"),
        "`.umbod/` rule must be inside the sentinel block: {body}",
    );
}

#[test]
fn cmd_init_gitignore_idempotent() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    run_init("alpha", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("first init must succeed");
    run_init("bravo", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("second init must succeed");

    let body = fs::read_to_string(dir.path().join(".gitignore"))
        .expect(".gitignore must exist after init");
    let umbod_count = body.lines().filter(|l| l.trim_end() == ".umbod/").count();
    assert_eq!(
        umbod_count, 1,
        "`.umbod/` rule must appear exactly once across topics: {body}",
    );
    let begin_count = body
        .lines()
        .filter(|l| l.trim_end() == "# >>> umbod-managed (do not edit between these markers) >>>")
        .count();
    let end_count = body
        .lines()
        .filter(|l| l.trim_end() == "# <<< umbod-managed <<<")
        .count();
    assert_eq!(begin_count, 1, "opening sentinel must appear once: {body}");
    assert_eq!(end_count, 1, "closing sentinel must appear once: {body}");
}

#[test]
fn cmd_init_gitignore_preserves_user_rules() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());

    // Pre-populate .gitignore with user rules and commit so the dirty
    // check inside run_init does not refuse.
    let gitignore_path = dir.path().join(".gitignore");
    fs::write(&gitignore_path, "target/\nnode_modules/\n").unwrap();
    {
        let mut idx = repo.index().unwrap();
        idx.add_path(Path::new(".gitignore")).unwrap();
        idx.write().unwrap();
        let tree_oid = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("umbod-test", "umbod-test@invalid.local").unwrap();
        let parent = repo.head().unwrap().peel_to_commit().unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "add user gitignore", &tree, &[&parent])
            .unwrap();
    }

    run_init("alpha", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init must succeed");

    let body = fs::read_to_string(&gitignore_path).expect(".gitignore must exist after init");
    assert!(
        body.contains("target/\n"),
        "user rule `target/` must be preserved verbatim: {body}",
    );
    assert!(
        body.contains("node_modules/\n"),
        "user rule `node_modules/` must be preserved verbatim: {body}",
    );
    assert!(
        body.contains(".umbod/"),
        "umbod-managed `.umbod/` rule must be appended: {body}",
    );
    // User rules must come before the sentinel block (we append).
    let target_pos = body.find("target/").unwrap();
    let sentinel_pos = body
        .find("# >>> umbod-managed")
        .expect("sentinel must be present");
    assert!(
        target_pos < sentinel_pos,
        "umbod block must be appended after user rules, not prepended: {body}",
    );
}

#[test]
fn cmd_init_no_worktree_dir_created() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    run_init("my-topic", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init must succeed");

    let worktrees_dir = dir.path().join(".umbod").join("worktrees");
    assert!(
        !worktrees_dir.exists(),
        "`.umbod/worktrees/` must not exist after init (post-A1 worktree creation \
         is the LLM runtime's responsibility); found at {}",
        worktrees_dir.display(),
    );
}

/// Architectural-invariant guard: `umbod init` must never create
/// `<project_root>/.umbod/worktrees/`. The amendment-A1 contract puts
/// worktree creation entirely in the LLM runtime's lane; if a future
/// regression silently re-introduces a `git worktree add` call inside
/// `run_init`, this test fails loudly the next time the suite runs.
///
/// The sibling [`cmd_init_no_worktree_dir_created`] covers the same
/// invariant, but is co-located with the broader happy-path checks.
/// This dedicated guard is named after the invariant so a future
/// breakage shows up in test output as a one-line failure message that
/// pinpoints the architectural rule, not a side effect.
#[test]
fn cmd_init_never_creates_umbod_worktrees_dir() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    let worktrees_dir = dir.path().join(".umbod").join("worktrees");
    assert!(
        !Path::new(&worktrees_dir).exists(),
        "fixture precondition: `.umbod/worktrees/` must not exist before init",
    );

    run_init("guard-topic", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("init must succeed");

    assert!(
        !Path::new(&worktrees_dir).exists(),
        "regression: `umbod init` must never create `{}`; the LLM runtime owns \
         worktree creation per amendment A1 (R02 architecture report)",
        worktrees_dir.display(),
    );
}

#[test]
fn cmd_init_rejects_invalid_slug_uppercase() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    let err = run_init("BadSlug", dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("invalid topic slug"), "unexpected msg: {msg}");
    common::expect_invalid_argument(&err);
}

#[test]
fn cmd_init_rejects_invalid_slug_leading_digit() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    let err = run_init("9topic", dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(err.to_string().contains("invalid topic slug"));
    common::expect_invalid_argument(&err);
}

#[test]
fn cmd_init_rejects_invalid_slug_empty() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    let err = run_init("", dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(err.to_string().contains("invalid topic slug"));
    common::expect_invalid_argument(&err);
}

#[test]
fn cmd_init_rejects_invalid_slug_with_spaces() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    let err = run_init("bad slug", dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(err.to_string().contains("invalid topic slug"));
    common::expect_invalid_argument(&err);
}

#[test]
fn cmd_init_rejects_collision_with_existing_topic() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    // Pre-create the topic dir under __threads__ in the main working tree.
    let main_topic_dir = dir.path().join("__threads__").join("dup");
    fs::create_dir_all(&main_topic_dir).unwrap();

    let err = run_init("dup", dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("already exists"),
        "unexpected msg: {err}"
    );
    common::expect_refused(&err);
}

#[test]
fn cmd_init_rejects_dirty_main_working_tree() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    // Dirty the tracked README in the main working tree.
    fs::write(dir.path().join("README.md"), "modified\n").unwrap();

    let err = run_init("topic-x", dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    let s = err.to_string();
    assert!(
        s.contains("uncommitted") && s.contains("README.md"),
        "expected a dirty-tree error naming README.md, got: {s}"
    );
    // Facts only: no remedy and no umbod command.
    for remedy in ["stash", "commit or", "umbod init"] {
        assert!(!s.contains(remedy), "refusal must not prescribe `{remedy}`, got: {s}");
    }
    common::expect_refused(&err);
}

#[test]
fn cmd_init_rejects_existing_topic_branch() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());

    // Manually create the branch first.
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("topic/existing", &head_commit, false).unwrap();

    let err = run_init("existing", dir.path(), OutputMode::Human, &ColorConfig::disabled()).unwrap_err();
    assert!(
        err.to_string().contains("already exists"),
        "unexpected msg: {err}"
    );
    common::expect_refused(&err);
}

/// `umbod init` must refuse (exit 7 / [`UmbodError::Refused`]) when a
/// foreign `.git/hooks/pre-commit` exists without the `# umbod-managed`
/// sentinel — this is Step 1's exit-code assertion for the hook-conflict
/// refusal near `init.rs:171`; `precommit_conflict.rs` and
/// `git_hooks.rs` already cover `install_precommit_hook`'s own
/// `ConflictRequiresForce` outcome directly, but nothing previously
/// drove that outcome through `run_init`'s error path end-to-end.
#[test]
fn cmd_init_rejects_hook_conflict_as_refused() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    let hooks_dir = dir.path().join(".git").join("hooks");
    fs::create_dir_all(&hooks_dir).unwrap();
    fs::write(
        hooks_dir.join("pre-commit"),
        "#!/bin/sh\necho \"user hook\"\nexit 0\n",
    )
    .unwrap();

    let err = run_init("topic-y", dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("init must refuse when a foreign pre-commit hook is present");
    assert!(
        err.to_string().contains("pre-commit"),
        "expected hook-conflict message, got: {err}"
    );
    // Facts only: no remedy and no umbod command.
    for remedy in ["back it up", "remove it", "re-running", "umbod init"] {
        assert!(
            !err.to_string().contains(remedy),
            "refusal must not prescribe `{remedy}`, got: {err}"
        );
    }
    common::expect_refused(&err);
}

#[test]
fn cmd_init_is_idempotent_for_hook_across_topics() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());

    run_init("topic-a", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("first init");

    // Hook installed once.
    let hook = dir.path().join(".git").join("hooks").join("pre-commit");
    let body_a = fs::read_to_string(&hook).unwrap();
    assert!(body_a.contains(HOOK_SENTINEL));

    run_init("topic-b", dir.path(), OutputMode::Human, &ColorConfig::disabled()).expect("second init");

    let body_b = fs::read_to_string(&hook).unwrap();
    assert_eq!(body_a, body_b, "hook must not be rewritten on second init");
}

// ---------------------------------------------------------------------------
// Step 1 addition: init gate respects configured working branch
// ---------------------------------------------------------------------------

/// `umbod init` must refuse (exit 7 / [`UmbodError::Refused`]) when HEAD is
/// NOT on the configured working branch.
///
/// Setup: `umbod.pi.branch = dev`, HEAD checked out on a non-`dev` branch.
/// Asserts: the error chain contains [`UmbodError::Refused`] naming `dev`.
#[test]
fn init_refused_off_working_branch() {
    if !common::git_cli_available() {
        eprintln!("skipping: git CLI not on PATH");
        return;
    }
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());

    // Configure working branch to `dev`.
    repo.config()
        .expect("config")
        .set_str("umbod.pi.branch", "dev")
        .expect("set umbod.pi.branch");

    // HEAD is on `main` (default after init_repo_with_main_commit). `umbod
    // init` must refuse because the configured working branch is `dev`, not
    // `main`. We do NOT create or check out `dev` — the test exercises the
    // case where the operator is on the wrong branch entirely.
    let err = run_init("init-gate-topic", dir.path(), OutputMode::Human, &ColorConfig::disabled())
        .expect_err("init must refuse when HEAD is not on the configured working branch");

    let refused = err
        .chain()
        .find_map(|e| e.downcast_ref::<UmbodError>())
        .unwrap_or_else(|| panic!("expected UmbodError in chain, got: {err}"));
    assert!(
        matches!(refused, UmbodError::Refused(_)),
        "expected UmbodError::Refused, got variant: {refused:?}"
    );
    let msg = refused.to_string();
    assert!(
        msg.contains("dev"),
        "refusal must name the configured working branch `dev`; got: {msg}"
    );

    drop(repo);
}
