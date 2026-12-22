//! Per-topic isolation (v0.11.0 `per_topic_isolation` leaf).
//!
//! Evidence: round-07 findings. `topics::enumerate_topics` is strict, so
//! one topic with an unparsable `STATUS.md` made every command fail for
//! every topic. Every test here scaffolds a healthy `alpha` and a `beta`
//! whose `STATUS.md` is corrupt, then drives one command through its
//! library handler:
//!
//! - commands targeting `alpha` must not see `beta` at all;
//! - commands targeting `beta` still fail with `E_SCHEMA`/2;
//! - an unknown slug still fails with `E_NOTFOUND`/4;
//! - a slug that is not a single path component never reads outside
//!   `__threads__/`;
//! - `next` lists `beta` as excluded instead of failing.
//!
//! `status`, the `questions` digest and `list` deliberately keep failing
//! as a whole (R03 defers their `invalid` rows to v0.12.0); they are
//! pinned elsewhere (`cmd_dashboard.rs`, `cmd_questions.rs`).

mod common;

use std::fs;
use std::path::Path;

use git2::Repository;
use serde_json::Value;
use tempfile::{tempdir, TempDir};
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::abort_cycle::run_abort_cycle;
use umbod::commands::llm::ask::{run_ask, AskRequest};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::diff::run_diff_to;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::commands::llm::inbox_ack::run_inbox_ack;
use umbod::inbox;
use umbod::cli::PriorityLevel;
use umbod::commands::pi::ack::run_ack;
use umbod::commands::pi::answer::run_answer_to;
use umbod::commands::pi::close::run_close;
use umbod::commands::pi::pause::run_pause;
use umbod::commands::pi::priority::run_priority;
use umbod::commands::pi::reopen::run_reopen;
use umbod::commands::pi::resume::run_resume;
use umbod::commands::pi::inbox::{run_inbox, InboxMutation};
use umbod::commands::pi::next::run_next_to;
use umbod::commands::pi::show::run_show_to;
use umbod::commands::shared::log::run_log_to;
use umbod::questions::{append_question, QuestionPriority};
use umbod::ux::color::ColorConfig;

const HEALTHY: &str = "alpha";
const BROKEN: &str = "beta";

/// Bytes written over `beta`'s `STATUS.md`: no frontmatter fence at all.
const CORRUPT_STATUS: &str = "this is not a STATUS file\n";

// --- fixtures ---------------------------------------------------------------

/// Scaffold `__threads__/<slug>/` with valid files. `INBOX.md` carries one
/// entry so `inbox-ack` has something to acknowledge.
///
/// NOT moved to `tests/common`: the `scaffold_*` family has 3+
/// incompatible signatures across the suite (see `seal_guards.rs`).
fn scaffold_topic(root: &Path, slug: &str) {
    let topic_dir = root.join("__threads__").join(slug);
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
    fs::write(topic_dir.join("INBOX.md"), "ts-1\nfirst entry\n\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
}

/// A committed git project on `main` holding healthy `alpha` and a `beta`
/// whose `STATUS.md` is corrupt. Committing keeps the L3 honesty gate and
/// the dirty-tree refusals out of the way: the only fault is `beta`.
fn broken_sibling_project() -> (TempDir, Repository) {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    scaffold_topic(dir.path(), HEALTHY);
    scaffold_topic(dir.path(), BROKEN);
    fs::write(
        dir.path().join("__threads__").join(BROKEN).join("STATUS.md"),
        CORRUPT_STATUS,
    )
    .unwrap();
    common::write_gitignore(dir.path(), &[]);
    common::commit_workdir(dir.path(), "test: scaffold healthy alpha and corrupt beta");
    (dir, repo)
}

/// Create `topic/<slug>` from HEAD and switch HEAD onto it.
///
/// NOT moved to `tests/common`: `checkout_topic_branch` has 3
/// incompatible signatures across the suite.
fn checkout_topic_branch(repo: &Repository, slug: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{slug}");
    if repo.find_branch(&branch_name, git2::BranchType::Local).is_err() {
        repo.branch(&branch_name, &head_commit, false).unwrap();
    }
    repo.set_head(&format!("refs/heads/{branch_name}")).unwrap();
}

fn color() -> ColorConfig {
    ColorConfig::disabled()
}

fn begin(root: &Path, slug: &str) -> anyhow::Result<()> {
    run_begin_cycle(root, slug, false, false, OutputMode::Human, &color())
}

fn finish_args(slug: &str) -> FinishCycleArgs {
    FinishCycleArgs {
        topic: slug.to_owned(),
        outcome: CycleOutcome::Open,
        next_decision: "pick the next thing".to_owned(),
        artifacts: vec![],
        roadmap_refs: vec![],
        escalation_reason: None,
        no_tag: false,
    }
}

/// `<root>/__threads__/alpha/cycles/cycle-NNN`, built by hand: the
/// library resolvers that would produce a `Topic` are the code under test.
fn cycle_dir(root: &Path, cycle_n: u32) -> std::path::PathBuf {
    root.join("__threads__")
        .join(HEALTHY)
        .join("cycles")
        .join(format!("cycle-{cycle_n:03}"))
}

/// Author `alpha`'s active cycle WORKLOG in place, uncommitted (the
/// unauthored-WORKLOG gate refuses a template-identical file).
fn author_worklog(root: &Path, cycle_n: u32) {
    let path = cycle_dir(root, cycle_n).join("WORKLOG.md");
    let mut content = fs::read_to_string(&path).unwrap_or_default();
    content.push_str("\nAuthored by the isolation fixture.\n");
    fs::write(&path, content).unwrap();
}

fn ask_request<'a>(topic: Option<&'a str>, text: &'a str) -> AskRequest<'a> {
    AskRequest {
        topic,
        id: None,
        text: Some(text),
        revise: false,
        withdraw: false,
        priority: None,
    }
}

/// Every single-slug command (LLM, PI read and PI mutation), run against `slug` from `root` (HEAD on
/// `main`, no cycle open). Returns `(command, result)` pairs so a test can
/// assert one exit contract over all of them.
fn run_every_command_on(root: &Path, slug: &str) -> Vec<(&'static str, anyhow::Result<()>)> {
    let mut sink: Vec<u8> = Vec::new();
    let c = color();
    vec![
        ("begin-cycle", begin(root, slug)),
        (
            "finish-cycle",
            run_finish_cycle(&finish_args(slug), root).map(|_| ()),
        ),
        ("abort-cycle", run_abort_cycle(root, slug).map(|_| ())),
        ("ask", run_ask(ask_request(Some(slug), "q?"), root, OutputMode::Human, &c)),
        (
            "diff",
            run_diff_to(root, slug, Some(0), None, OutputMode::Human, &c, &mut sink),
        ),
        (
            "inbox-ack",
            run_inbox_ack(slug, &["0".repeat(64)], root, OutputMode::Human, &c),
        ),
        (
            "answer",
            run_answer_to(
                slug, "Q-001", Some("a"), false, false, false, false, root, OutputMode::Human, &c,
                &mut sink,
            ),
        ),
        (
            "inbox",
            run_inbox(slug, InboxMutation::New { text: "note".to_owned(), re_cycle: None }, root, OutputMode::Human, &c),
        ),
        ("show", run_show_to(root, slug, OutputMode::Human, &c, &mut sink)),
        ("log", run_log_to(root, slug, None, OutputMode::Human, &c, &mut sink)),
        ("ack", run_ack(slug, root, OutputMode::Human, &c)),
        ("pause", run_pause(slug, root, OutputMode::Human, &c)),
        ("resume", run_resume(slug, root, OutputMode::Human, &c)),
        ("close", run_close(slug, root, OutputMode::Human, &c)),
        ("reopen", run_reopen(slug, root, true, OutputMode::Human, &c)),
        (
            "priority",
            run_priority(slug, root, PriorityLevel::High, OutputMode::Human, &c),
        ),
    ]
}

// --- 1. a broken sibling is invisible to single-slug commands ----------------

#[test]
fn isolation_begin_ignores_broken_sibling() {
    let (dir, repo) = broken_sibling_project();
    checkout_topic_branch(&repo, HEALTHY);
    begin(dir.path(), HEALTHY).expect("begin-cycle on alpha must ignore broken beta");
    assert!(cycle_dir(dir.path(), 0).is_dir(), "begin-cycle must have opened cycle-000");
}

#[test]
fn isolation_finish_ignores_broken_sibling() {
    let (dir, repo) = broken_sibling_project();
    checkout_topic_branch(&repo, HEALTHY);
    begin(dir.path(), HEALTHY).expect("begin-cycle");
    author_worklog(dir.path(), 0);
    let out = run_finish_cycle(&finish_args(HEALTHY), dir.path())
        .expect("finish-cycle on alpha must ignore broken beta");
    assert_eq!(out.topic, HEALTHY);
}

#[test]
fn isolation_abort_ignores_broken_sibling() {
    let (dir, repo) = broken_sibling_project();
    checkout_topic_branch(&repo, HEALTHY);
    begin(dir.path(), HEALTHY).expect("begin-cycle");
    let out = run_abort_cycle(dir.path(), HEALTHY)
        .expect("abort-cycle on alpha must ignore broken beta");
    assert_eq!(out.cycle, Some(0));
}

#[test]
fn isolation_ask_ignores_broken_sibling() {
    let (dir, _repo) = broken_sibling_project();
    run_ask(
        ask_request(Some(HEALTHY), "what now?"),
        dir.path(),
        OutputMode::Human,
        &color(),
    )
    .expect("ask -t alpha must ignore broken beta");
    let questions =
        fs::read_to_string(dir.path().join("__threads__").join(HEALTHY).join("QUESTIONS.md"))
            .unwrap();
    assert!(questions.contains("what now?"), "question must land in alpha: {questions}");
}

#[test]
fn isolation_ask_inferred_topic_ignores_broken_sibling() {
    let (dir, repo) = broken_sibling_project();
    checkout_topic_branch(&repo, HEALTHY);
    run_ask(ask_request(None, "inferred?"), dir.path(), OutputMode::Human, &color())
        .expect("ask with HEAD on topic/alpha must ignore broken beta");
}

#[test]
fn isolation_ask_glob_ignores_non_matching_broken_sibling() {
    let (dir, _repo) = broken_sibling_project();
    run_ask(ask_request(Some("alp*"), "glob?"), dir.path(), OutputMode::Human, &color())
        .expect("a glob matching only alpha must not parse beta");
}

#[test]
fn isolation_ask_glob_matching_broken_topic_is_schema_invalid() {
    let (dir, _repo) = broken_sibling_project();
    let err = run_ask(ask_request(Some("bet*"), "glob?"), dir.path(), OutputMode::Human, &color())
        .expect_err("a glob resolving to the broken topic must fail");
    let e = common::expect_schema_invalid(&err);
    assert!(
        e.to_string().contains("STATUS.md"),
        "the error must name the broken file; got: {e}"
    );
}

#[test]
fn isolation_pattern_ambiguity_counts_a_broken_topic_by_name() {
    // `bet` is a substring of the broken `beta` and of the healthy
    // `better`: two candidates, so the answer is the ambiguity refusal
    // naming both, not a silent pick of the healthy one.
    let (dir, _repo) = broken_sibling_project();
    scaffold_topic(dir.path(), "better");
    let err = run_ask(ask_request(Some("bet"), "which?"), dir.path(), OutputMode::Human, &color())
        .expect_err("two candidates must be refused");
    let e = common::expect_refused(&err);
    let msg = e.to_string();
    assert!(
        msg.contains("beta") && msg.contains("better"),
        "the refusal must list both candidates; got: {msg}"
    );
}

#[test]
fn isolation_diff_ignores_broken_sibling() {
    let (dir, repo) = broken_sibling_project();
    checkout_topic_branch(&repo, HEALTHY);
    begin(dir.path(), HEALTHY).expect("begin-cycle");
    let mut buf: Vec<u8> = Vec::new();
    run_diff_to(dir.path(), HEALTHY, Some(0), None, OutputMode::Human, &color(), &mut buf)
        .expect("diff on alpha must ignore broken beta");
}

#[test]
fn isolation_inbox_ack_ignores_broken_sibling() {
    let (dir, repo) = broken_sibling_project();
    checkout_topic_branch(&repo, HEALTHY);
    begin(dir.path(), HEALTHY).expect("begin-cycle");
    let inbox =
        fs::read_to_string(dir.path().join("__threads__").join(HEALTHY).join("INBOX.md")).unwrap();
    let digest = inbox::parse(&inbox).entries[0].digest.clone();
    run_inbox_ack(HEALTHY, &[digest], dir.path(), OutputMode::Human, &color())
        .expect("inbox-ack on alpha must ignore broken beta");
}

#[test]
fn isolation_answer_ignores_broken_sibling() {
    let (dir, _repo) = broken_sibling_project();
    let questions = dir.path().join("__threads__").join(HEALTHY).join("QUESTIONS.md");
    let id = append_question(&questions, "which way?", None, QuestionPriority::Soft).unwrap();
    let mut buf: Vec<u8> = Vec::new();
    run_answer_to(
        HEALTHY, &id, Some("left"), false, false, false, false, dir.path(), OutputMode::Human,
        &color(), &mut buf,
    )
    .expect("answer on alpha must ignore broken beta");
    assert!(fs::read_to_string(&questions).unwrap().contains("left"));
}

#[test]
fn isolation_answer_pattern_ignores_non_matching_broken_sibling() {
    let (dir, _repo) = broken_sibling_project();
    let questions = dir.path().join("__threads__").join(HEALTHY).join("QUESTIONS.md");
    let id = append_question(&questions, "which way?", None, QuestionPriority::Soft).unwrap();
    let mut buf: Vec<u8> = Vec::new();
    run_answer_to(
        "alp", &id, Some("right"), false, false, false, false, dir.path(), OutputMode::Human,
        &color(), &mut buf,
    )
    .expect("a pattern matching only alpha must not parse beta");
}

#[test]
fn isolation_answer_pattern_matching_broken_topic_is_schema_invalid() {
    let (dir, _repo) = broken_sibling_project();
    let mut buf: Vec<u8> = Vec::new();
    let err = run_answer_to(
        "bet", "Q-001", Some("x"), false, false, false, false, dir.path(), OutputMode::Human,
        &color(), &mut buf,
    )
    .expect_err("a pattern resolving to the broken topic must fail");
    let e = common::expect_schema_invalid(&err);
    assert!(
        e.to_string().contains("STATUS.md"),
        "the error must name the broken file; got: {e}"
    );
}

#[test]
fn isolation_inbox_ignores_broken_sibling() {
    let (dir, _repo) = broken_sibling_project();
    run_inbox(HEALTHY, InboxMutation::New { text: "a note".to_owned(), re_cycle: None }, dir.path(), OutputMode::Human, &color())
        .expect("inbox on alpha must ignore broken beta");
    let inbox =
        fs::read_to_string(dir.path().join("__threads__").join(HEALTHY).join("INBOX.md")).unwrap();
    assert!(inbox.contains("a note"));
}

#[test]
fn isolation_show_ignores_broken_sibling() {
    let (dir, _repo) = broken_sibling_project();
    let mut buf: Vec<u8> = Vec::new();
    run_show_to(dir.path(), HEALTHY, OutputMode::Json, &color(), &mut buf)
        .expect("show on alpha must ignore broken beta");
    let parsed: Value = serde_json::from_slice(&buf).expect("show --json must be valid JSON");
    assert_eq!(parsed["topic"], HEALTHY);
}

#[test]
fn isolation_log_ignores_broken_sibling() {
    let (dir, _repo) = broken_sibling_project();
    let mut buf: Vec<u8> = Vec::new();
    run_log_to(dir.path(), HEALTHY, None, OutputMode::Json, &color(), &mut buf)
        .expect("log on alpha must ignore broken beta");
    let parsed: Value = serde_json::from_slice(&buf).expect("log --json must be valid JSON");
    assert_eq!(parsed["topic"], HEALTHY);
}

// --- 2. the exit contracts are unchanged -------------------------------------

#[test]
fn isolation_broken_target_is_schema_invalid() {
    let (dir, _repo) = broken_sibling_project();
    for (command, result) in run_every_command_on(dir.path(), BROKEN) {
        let err = result.expect_err(&format!("{command} on the broken topic must fail"));
        let e = common::expect_schema_invalid(&err);
        assert!(
            e.to_string().contains("STATUS.md"),
            "{command}: the error must name the broken file; got: {e}"
        );
    }
}

#[test]
fn isolation_unknown_slug_is_not_found() {
    let (dir, _repo) = broken_sibling_project();
    for (command, result) in run_every_command_on(dir.path(), "ghost") {
        let err = result.expect_err(&format!("{command} on an unknown slug must fail"));
        common::expect_not_found(&err);
    }
}

#[test]
fn isolation_rejects_path_traversal_slug() {
    let (dir, _repo) = broken_sibling_project();
    // Decoys OUTSIDE `__threads__/`, each with a corrupt STATUS.md: were
    // any of them read, the command would fail with E_SCHEMA instead of
    // E_NOTFOUND. `<root>/alpha` is what `../alpha` resolves to from
    // `__threads__/`; `<root>/__threads__/alpha/../beta` would resolve to
    // the (also corrupt) sibling and must be refused the same way.
    let decoy = dir.path().join("alpha");
    fs::create_dir_all(&decoy).unwrap();
    fs::write(decoy.join("STATUS.md"), CORRUPT_STATUS).unwrap();
    fs::write(dir.path().join("STATUS.md"), CORRUPT_STATUS).unwrap();

    for slug in ["../alpha", "..", "alpha/../beta", "./alpha", "alpha/", "../.."] {
        for (command, result) in run_every_command_on(dir.path(), slug) {
            let err = result.expect_err(&format!("{command} on `{slug}` must fail"));
            common::expect_not_found(&err);
        }
    }
}

#[cfg(unix)]
#[test]
fn isolation_symlinked_topic_dir_is_not_found() {
    // `enumerate_topics` has never listed a symlinked directory as a
    // topic (`DirEntry::file_type` does not follow links); resolving a
    // single slug must not start following one.
    let (dir, _repo) = broken_sibling_project();
    let threads = dir.path().join("__threads__");
    std::os::unix::fs::symlink(threads.join(HEALTHY), threads.join("linked")).unwrap();
    let mut buf: Vec<u8> = Vec::new();
    let err = run_show_to(dir.path(), "linked", OutputMode::Human, &color(), &mut buf)
        .expect_err("a symlinked topic dir is not a topic");
    common::expect_not_found(&err);
}

// --- 3. `next` lists the broken topic as excluded ----------------------------

#[test]
fn isolation_next_excludes_broken_topic() {
    let (dir, _repo) = broken_sibling_project();
    let mut buf: Vec<u8> = Vec::new();
    run_next_to(dir.path(), true, OutputMode::Json, &color(), &mut buf)
        .expect("next must exit 0 when one topic is broken");
    let parsed: Value = serde_json::from_slice(&buf).expect("next --json must be valid JSON");
    assert_eq!(parsed["winner"], HEALTHY, "the healthy topic must still win");
    let trace = parsed["trace"].as_array().expect("--explain carries the trace");
    let beta = trace
        .iter()
        .find(|row| row["topic"] == BROKEN)
        .unwrap_or_else(|| panic!("beta must be listed in the trace; got: {trace:?}"));
    let reason = beta["excluded_reason"]
        .as_str()
        .expect("a broken topic must carry an excluded_reason");
    assert!(reason.contains("STATUS.md"), "reason must name STATUS.md; got: {reason}");
    // No JSON schema change: the broken row has exactly the keys of a
    // healthy row.
    let alpha = trace.iter().find(|row| row["topic"] == HEALTHY).expect("alpha row");
    let keys = |v: &Value| -> Vec<String> {
        v.as_object().unwrap().keys().cloned().collect()
    };
    assert_eq!(keys(beta), keys(alpha), "row shape must be unchanged");

    // Without --explain the payload is still just the winner pair.
    let mut plain: Vec<u8> = Vec::new();
    run_next_to(dir.path(), false, OutputMode::Json, &color(), &mut plain).expect("next");
    let plain: Value = serde_json::from_slice(&plain).unwrap();
    assert_eq!(plain["winner"], HEALTHY);
    assert!(plain.get("trace").is_none(), "no trace without --explain; got: {plain}");

    // The human trace carries the same fact on beta's line.
    let mut human: Vec<u8> = Vec::new();
    run_next_to(dir.path(), true, OutputMode::Human, &color(), &mut human).expect("next");
    let human = String::from_utf8(human).unwrap();
    let line = human
        .lines()
        .find(|l| l.contains(BROKEN))
        .unwrap_or_else(|| panic!("beta must have a trace line; got:\n{human}"));
    assert!(
        line.contains("excluded: STATUS.md unreadable"),
        "beta's line must say why it is excluded; got: {line}"
    );
}

#[test]
fn isolation_next_never_selects_broken_topic() {
    // The only other topic is broken: nothing is eligible.
    let dir = tempdir().unwrap();
    common::init_repo_with_main_commit(dir.path());
    scaffold_topic(dir.path(), BROKEN);
    fs::write(
        dir.path().join("__threads__").join(BROKEN).join("STATUS.md"),
        CORRUPT_STATUS,
    )
    .unwrap();
    let mut buf: Vec<u8> = Vec::new();
    run_next_to(dir.path(), true, OutputMode::Json, &color(), &mut buf)
        .expect("next must exit 0 even when every topic is broken");
    let parsed: Value = serde_json::from_slice(&buf).unwrap();
    assert!(parsed["winner"].is_null(), "a broken topic is never the winner; got: {parsed}");
    assert_eq!(parsed["trace"].as_array().unwrap().len(), 1);
}

// --- 4. a topic is addressed only by its exact directory name ----------------

/// True when `dir`'s file system resolves `PROBE` to a directory created
/// as `probe` (the macOS default). The case-variant tests only mean
/// something there.
fn fs_is_case_insensitive() -> bool {
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("probe")).unwrap();
    dir.path().join("PROBE").is_dir()
}

/// HEAD, every ref name, and the porcelain status (tracked and
/// untracked), as one comparable string.
fn repo_fingerprint(repo: &Repository) -> String {
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    let mut refs: Vec<String> = repo
        .references()
        .unwrap()
        .map(|r| r.unwrap().name().unwrap().to_owned())
        .collect();
    refs.sort();
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(true);
    let mut status: Vec<String> = repo
        .statuses(Some(&mut opts))
        .unwrap()
        .iter()
        .map(|e| format!("{:?} {}", e.status(), e.path().unwrap_or("?")))
        .collect();
    status.sort();
    format!("head={head}\nrefs={refs:?}\nstatus={status:?}")
}

#[test]
fn isolation_case_variant_slug_is_not_found_and_changes_nothing() {
    if !fs_is_case_insensitive() {
        eprintln!("skipped: case-sensitive file system, `ALPHA` cannot reach `alpha`");
        return;
    }
    // `ALPHA` opens `__threads__/alpha/` on a case-insensitive file
    // system. A command that accepted it would commit as `chore(ALPHA)`,
    // mint `refs/umbod/snapshots/ALPHA/..` and leave a rename in the
    // index. The name comparison of v0.10.0 answered E_NOTFOUND.
    let (dir, _repo) = broken_sibling_project();
    // A second handle: the first stays free of libgit2 caches.
    let repo = Repository::open(dir.path()).unwrap();
    for variant in ["ALPHA", "Alpha", "aLPHA"] {
        for (command, result) in run_every_command_on(dir.path(), variant) {
            let before_each = repo_fingerprint(&repo);
            let err = result.expect_err(&format!("{command} on `{variant}` must fail"));
            common::expect_not_found(&err);
            assert_eq!(
                repo_fingerprint(&repo),
                before_each,
                "{command} on `{variant}` must leave the repository untouched"
            );
        }
    }
    let after = repo_fingerprint(&repo);
    assert!(after.contains("status=[]"), "working tree must stay clean; got: {after}");
}

#[test]
fn isolation_case_variant_pattern_matches_nothing() {
    if !fs_is_case_insensitive() {
        eprintln!("skipped: case-sensitive file system");
        return;
    }
    // Patterns match directory names as spelled; `ALPHA` is no match.
    let (dir, _repo) = broken_sibling_project();
    let err = run_ask(ask_request(Some("ALPHA"), "q?"), dir.path(), OutputMode::Human, &color())
        .expect_err("`ALPHA` matches no directory name");
    common::expect_not_found(&err);
}
