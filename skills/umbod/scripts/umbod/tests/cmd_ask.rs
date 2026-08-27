//! Integration tests for `umbod ask` — create / `--revise` / `--withdraw`.
//!
//! Test groups:
//!
//! 1. **Create mode** (in-process `run_ask`): first-ask ID minting,
//!    auto-increment, parser round-trip, mid-cycle `asked:` stamping,
//!    pre-cycle omission, unknown topic, soft-default / hard priority.
//! 2. **Topic resolution** (in-process + one binary-spawn pair): an
//!    explicit `-t` pattern is unaffected by the grammar rebuild;
//!    `-t`-omitted HEAD inference is exercised by spawning the real
//!    binary from a repo checked out onto `topic/<slug>` (needed to
//!    assert on the printed summary text, which `run_ask` writes
//!    straight to stdout) and from `main` with no `-t` (clear refusal).
//! 3. **Revise / withdraw** (in-process `run_ask` + `apply_mutation` to
//!    fabricate non-open fixtures): text-only / priority-only / both
//!    revise, the no-change refusal (and its precedence under `NotOpen`
//!    on a dismissed question), refusal on answered/dismissed questions,
//!    and the `--withdraw` tombstone's `agent` actor. The stall-counter
//!    consequence of `--withdraw` is the `ripple_integrity` leaf's to
//!    test, not this one's.
//! 4. **Clap arity table** (binary-spawn, exit-code only): `--revise`
//!    without `-i`, `-i` in create mode, and the retired positional
//!    `ask <topic> "text"` grammar — all rejected at the clap layer,
//!    all exiting 2.
//!
//! The handler does no PI-branch-alignment gating (agents run
//! `--revise`/`--withdraw` mid-cycle on `topic/<slug>`), so group 1/3
//! tests run against a plain `tempfile::tempdir()` with a synthetic
//! `__threads__/<slug>/` layout and no `git init` at all.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::llm::ask::{run_ask, AskRequest};
use umbod::questions::{
    apply_mutation, parse_questions, AnswerMode, DismissActor, Mutation, MutationContext,
    QuestionPriority, QuestionStatus,
};
use umbod::state::{StatusFrontmatter, TopicState};
use umbod::ux::color::ColorConfig;

const TOPIC: &str = "alpha";

/// Lay out a synthetic topic at `<root>/__threads__/<slug>/`. By default
/// no `cycles/` dir is created; tests that exercise the mid-cycle path
/// add one explicitly.
/// NOT moved to `tests/common`: omits `cycles/cycle-001/` and
/// `QUESTIONS.md` (this file's `append_question` creates the latter) --
/// a real divergence from the other `make_topic` copies, not cosmetic
/// -- so the family as a whole stays put. See `cmd_ack.rs`'s copy for
/// the one pair that IS byte-identical.
fn make_topic(root: &Path, slug: &str, fm: &StatusFrontmatter) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let yaml = serde_yaml::to_string(fm).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic test topic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    // Intentionally no QUESTIONS.md — `append_question` creates it.
}

fn add_cycle_dir(root: &Path, slug: &str, n: u32) {
    let cycle_dir = root
        .join("__threads__")
        .join(slug)
        .join("cycles")
        .join(format!("cycle-{n:03}"));
    fs::create_dir_all(&cycle_dir).unwrap();
}

fn read_questions(root: &Path, slug: &str) -> String {
    let p = root.join("__threads__").join(slug).join("QUESTIONS.md");
    fs::read_to_string(p).unwrap_or_default()
}

fn topic_root(root: &Path, slug: &str) -> std::path::PathBuf {
    root.join("__threads__").join(slug)
}

/// Build a create-mode [`AskRequest`]. `priority = None` takes the
/// mode default (soft).
fn create_req<'a>(topic: Option<&'a str>, text: &'a str, priority: Option<QuestionPriority>) -> AskRequest<'a> {
    AskRequest {
        topic,
        id: None,
        text: Some(text),
        revise: false,
        withdraw: false,
        priority,
    }
}

/// Build a `--revise` [`AskRequest`]. Either `text` or `priority` (or
/// both) may be `None` — `apply_mutation`'s `Mutation::Revise` leaves a
/// `None` field unchanged.
fn revise_req<'a>(
    topic: Option<&'a str>,
    id: &'a str,
    text: Option<&'a str>,
    priority: Option<QuestionPriority>,
) -> AskRequest<'a> {
    AskRequest {
        topic,
        id: Some(id),
        text,
        revise: true,
        withdraw: false,
        priority,
    }
}

/// Build a `--withdraw` [`AskRequest`]. `text` is the optional
/// withdrawal reason (auto-fills when `None`).
fn withdraw_req<'a>(topic: Option<&'a str>, id: &'a str, text: Option<&'a str>) -> AskRequest<'a> {
    AskRequest {
        topic,
        id: Some(id),
        text,
        revise: false,
        withdraw: true,
        priority: None,
    }
}

// ----------------------------------------------------------------------------
// Create mode
// ----------------------------------------------------------------------------

#[test]
fn cmd_ask_first_question_mints_q001() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_ask(
        create_req(Some(TOPIC), "what dtype budget?", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("ask must succeed");

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("## Q-001 what dtype budget?"),
        "expected Q-001 header, got: {body}"
    );
}

#[test]
fn cmd_ask_subsequent_questions_auto_increment() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    for text in ["first?", "second?", "third?"] {
        run_ask(
            create_req(Some(TOPIC), text, None),
            dir.path(),
            OutputMode::Human,
            &ColorConfig::disabled(),
        )
        .unwrap();
    }

    let body = read_questions(dir.path(), TOPIC);
    assert!(body.contains("## Q-001 first?"));
    assert!(body.contains("## Q-002 second?"));
    assert!(body.contains("## Q-003 third?"));
}

#[test]
fn cmd_ask_round_trips_through_parser() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    add_cycle_dir(dir.path(), TOPIC, 2);

    run_ask(
        create_req(Some(TOPIC), "what dtype budget?", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();
    run_ask(
        create_req(Some(TOPIC), "batch size?", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let qpath = topic_root(dir.path(), TOPIC).join("QUESTIONS.md");
    let parsed = parse_questions(&qpath).expect("parser accepts written file");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].id, "Q-001");
    assert_eq!(parsed[0].prompt, "what dtype budget?");
    assert_eq!(parsed[0].asked_cycle, Some(2));
    assert!(parsed[0].is_open(), "newly minted question is open");
    assert_eq!(parsed[1].id, "Q-002");
    assert_eq!(parsed[1].prompt, "batch size?");
    assert_eq!(parsed[1].asked_cycle, Some(2));
}

#[test]
fn cmd_ask_mid_cycle_records_asked_cycle() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    add_cycle_dir(dir.path(), TOPIC, 5);

    run_ask(
        create_req(Some(TOPIC), "blocking?", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("*asked: cycle-005*"),
        "expected zero-padded `*asked: cycle-005*` line, got: {body}"
    );
}

#[test]
fn cmd_ask_pre_cycle_omits_asked_line() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    // No add_cycle_dir — pre-cycle ask.

    run_ask(
        create_req(Some(TOPIC), "early thought?", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        !body.contains("*asked:"),
        "pre-cycle ask must not emit `*asked:` line; got: {body}"
    );
    assert!(
        body.contains("## Q-001 early thought?"),
        "Q-001 still minted; got: {body}"
    );
}

#[test]
fn cmd_ask_unknown_topic_errors() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    let err = run_ask(
        create_req(Some("ghost"), "won't land", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("unknown topic must error");
    common::expect_not_found(&err);
    let msg = err.to_string();
    assert!(msg.contains("ghost"), "expected slug in error, got: {msg}");
}

#[test]
fn cmd_ask_ambiguous_topic_pattern_refused() {
    // A `-t` pattern matching more than one topic must refuse as
    // `UmbodError::Refused`/exit 7 — the same policy `umbod answer`
    // already applies (see `cmd_answer.rs`'s
    // `cmd_answer_ambiguous_topic_pattern_lists_every_candidate`). Before
    // the `TopicMatchError::Ambiguous` unification, `ask.rs`'s private
    // `map_topic_match_error` mapped this to `InvalidArgument`/exit 8
    // instead, diverging from `answer` for no principled reason.
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    make_topic(
        dir.path(),
        "alphabeta",
        &common::default_status("alphabeta", TopicState::Active),
    );

    let err = run_ask(
        create_req(Some("alph"), "won't land", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("a pattern matching two topics must refuse as ambiguous");
    common::expect_refused(&err);
    let msg = err.to_string();
    assert!(msg.contains("alpha"), "candidate `alpha` missing from message: {msg}");
    assert!(msg.contains("alphabeta"), "candidate `alphabeta` missing from message: {msg}");
}

#[test]
fn ask_default_writes_soft_priority() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_ask(
        create_req(Some(TOPIC), "decision pending?", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("ask must succeed");

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("*priority: soft*"),
        "default ask must write *priority: soft*; got: {body}"
    );
    let qs = parse_questions(&topic_root(dir.path(), TOPIC).join("QUESTIONS.md")).unwrap();
    assert_eq!(qs.len(), 1);
    assert_eq!(qs[0].priority, QuestionPriority::Soft);
}

#[test]
fn ask_hard_writes_hard_priority() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    run_ask(
        create_req(Some(TOPIC), "blocking?", Some(QuestionPriority::Hard)),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("hard-priority ask must succeed");

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("*priority: hard*"),
        "--priority hard ask must write *priority: hard*; got: {body}"
    );
    let qs = parse_questions(&topic_root(dir.path(), TOPIC).join("QUESTIONS.md")).unwrap();
    assert_eq!(qs[0].priority, QuestionPriority::Hard);
}

// ----------------------------------------------------------------------------
// Topic resolution — `-t`-optional HEAD inference
// ----------------------------------------------------------------------------

/// Create branch `topic/<slug>` from current HEAD and switch HEAD onto
/// it (ref-only — no working-tree checkout, since `topic_slug_from_head`
/// only ever reads `repo.head().shorthand()`).
///
/// NOT moved to `tests/common`: `checkout_topic_branch` has 3+
/// incompatible signatures across the suite (see `cmd_begin_cycle.rs`'s
/// copy for the canonical rationale); this file's copy stays put with
/// them.
fn checkout_topic_branch(repo: &Repository, slug: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{slug}");
    if repo.find_branch(&branch_name, git2::BranchType::Local).is_err() {
        repo.branch(&branch_name, &head_commit, false).unwrap();
    }
    repo.set_head(&format!("refs/heads/{branch_name}")).unwrap();
}

#[test]
fn cmd_ask_infers_topic_from_head_and_names_it_in_summary() {
    let dir = tempdir().unwrap();
    let repo = common::init_repo_with_main_commit(dir.path());
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    checkout_topic_branch(&repo, TOPIC);

    // Spawn the real binary (rather than calling `run_ask` in-process) so
    // we can assert on the printed human summary — `run_ask` writes it
    // straight to stdout, with no writer-injection point for tests to
    // hook in-process.
    let output = Command::new(common::umbod_bin())
        .args(["ask", "inferred topic question?"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");

    assert!(
        output.status.success(),
        "ask with HEAD on topic/{TOPIC} and no -t must succeed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(TOPIC),
        "summary must name the resolved slug `{TOPIC}`; got: {stdout}"
    );

    let body = read_questions(dir.path(), TOPIC);
    assert!(
        body.contains("inferred topic question?"),
        "question must land under the inferred topic; got: {body}"
    );
}

#[test]
fn cmd_ask_from_main_with_no_topic_flag_errors_demanding_dash_t() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    // HEAD stays on `main` — never checked out onto `topic/<slug>`.

    let output = Command::new(common::umbod_bin())
        .args(["ask", "will not land"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");

    assert!(
        !output.status.success(),
        "ask with no -t on `main` (not a topic branch) must fail"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("-t") || stderr.contains("--topic"),
        "error must clearly demand -t/--topic, not guess; got: {stderr}"
    );
    assert!(
        !read_questions(dir.path(), TOPIC).contains("will not land"),
        "the question must NOT have landed anywhere on a failed inference"
    );
}

// ----------------------------------------------------------------------------
// Revise / withdraw
// ----------------------------------------------------------------------------

fn parsed_q1(root: &Path, slug: &str) -> umbod::questions::Question {
    parse_questions(&topic_root(root, slug).join("QUESTIONS.md"))
        .unwrap()
        .into_iter()
        .find(|q| q.id == "Q-001")
        .expect("Q-001 must exist")
}

#[test]
fn ask_revise_text_only_changes_prompt_leaves_priority() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "original prompt", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    run_ask(
        revise_req(Some(TOPIC), "Q-001", Some("revised prompt"), None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("text-only revise must succeed");

    let q = parsed_q1(dir.path(), TOPIC);
    assert_eq!(q.prompt, "revised prompt");
    assert_eq!(q.priority, QuestionPriority::Soft, "priority must stay at its create-time default");
}

#[test]
fn ask_revise_priority_only_changes_priority_leaves_prompt() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "original prompt", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    run_ask(
        revise_req(Some(TOPIC), "Q-001", None, Some(QuestionPriority::Hard)),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("priority-only revise must succeed");

    let q = parsed_q1(dir.path(), TOPIC);
    assert_eq!(q.prompt, "original prompt", "prompt must be untouched");
    assert_eq!(q.priority, QuestionPriority::Hard);
}

#[test]
fn ask_revise_both_text_and_priority() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "original prompt", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    run_ask(
        revise_req(Some(TOPIC), "Q-001", Some("new prompt"), Some(QuestionPriority::Hard)),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("combined revise must succeed");

    let q = parsed_q1(dir.path(), TOPIC);
    assert_eq!(q.prompt, "new prompt");
    assert_eq!(q.priority, QuestionPriority::Hard);
}

#[test]
fn ask_revise_no_change_refused() {
    // Defect fixed by the v0.8.1 mutation-preconditions leaf: `--revise`
    // with neither `TEXT` nor `--priority` used to exit 0 reporting "no
    // change" — a spec-stated refusal that had been dropped. It must
    // now be an explicit, specific refusal.
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "original prompt", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let err = run_ask(
        revise_req(Some(TOPIC), "Q-001", None, None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("--revise with neither TEXT nor --priority must be refused");
    let msg = err.to_string();
    assert!(msg.contains("no change"), "expected a specific no-change refusal, got: {msg}");

    // The refusal must be a no-op: the question is untouched.
    let q = parsed_q1(dir.path(), TOPIC);
    assert_eq!(q.prompt, "original prompt");
    assert_eq!(q.priority, QuestionPriority::Soft);
}

#[test]
fn ask_revise_no_change_on_dismissed_question_is_not_open_not_no_change() {
    // Precedence test: on a question that is BOTH not-open AND given no
    // change to apply, `NotOpen` must fire first — it names the real
    // blocker (the question is settled), whereas `NoChangeRequested`
    // would send the caller down a dead end (adding text would still be
    // refused).
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "will be dismissed", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();
    pi_dismiss_q1(dir.path(), TOPIC);

    let err = run_ask(
        revise_req(Some(TOPIC), "Q-001", None, None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("revise on a dismissed question must be refused");
    let msg = err.to_string();
    assert!(msg.contains("not open"), "expected NotOpen to take precedence, got: {msg}");
    assert!(!msg.contains("no change"), "must not report NoChangeRequested here: {msg}");
}

#[test]
fn ask_withdraw_records_agent_actor_and_dismisses() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "moot question", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    run_ask(
        withdraw_req(Some(TOPIC), "Q-001", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("withdraw on an open question must succeed");

    let q = parsed_q1(dir.path(), TOPIC);
    assert_eq!(q.status(), QuestionStatus::Dismissed);
    let dismissal = q.dismissed.as_ref().expect("dismissal tombstone must be present");
    assert_eq!(
        dismissal.actor,
        Some(DismissActor::Agent),
        "withdraw must record actor `agent`, distinct from a PI dismiss"
    );
}

#[test]
fn ask_withdraw_omitted_reason_auto_fills() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "moot question", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    run_ask(
        withdraw_req(Some(TOPIC), "Q-001", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect("withdraw with no reason must still succeed via auto-fill");

    let q = parsed_q1(dir.path(), TOPIC);
    let body = &q.dismissed.as_ref().unwrap().body;
    assert!(
        !body.trim().is_empty(),
        "omitted --withdraw reason must auto-fill a non-empty body"
    );
}

/// Move `Q-001` under `slug` to `answered` via `apply_mutation` directly
/// — `umbod answer` is a sibling leaf's CLI surface, not yet wired up,
/// so the fixture reaches straight for the shared mutation engine that
/// leaf will eventually front.
fn answer_q1(root: &Path, slug: &str) {
    let qpath = topic_root(root, slug).join("QUESTIONS.md");
    apply_mutation(
        &qpath,
        "Q-001",
        Mutation::Answer {
            mode: AnswerMode::FillOpen,
            text: "an answer".to_owned(),
        },
        MutationContext { today: "2026-01-01", cycle: None },
    )
    .expect("fixture answer must succeed");
}

/// Move `Q-001` under `slug` to `dismissed` (PI actor) via
/// `apply_mutation` directly — see [`answer_q1`] for why this bypasses
/// the CLI surface.
fn pi_dismiss_q1(root: &Path, slug: &str) {
    let qpath = topic_root(root, slug).join("QUESTIONS.md");
    apply_mutation(
        &qpath,
        "Q-001",
        Mutation::Dismiss {
            reason: Some("stale".to_owned()),
            actor: DismissActor::Pi,
        },
        MutationContext { today: "2026-01-01", cycle: None },
    )
    .expect("fixture PI-dismiss must succeed");
}

#[test]
fn ask_revise_refused_on_answered_question() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "will be answered", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();
    answer_q1(dir.path(), TOPIC);

    let err = run_ask(
        revise_req(Some(TOPIC), "Q-001", Some("too late"), None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("revise on an answered question must be refused");
    let msg = err.to_string();
    assert!(msg.contains("not open"), "expected a not-open refusal, got: {msg}");
}

#[test]
fn ask_withdraw_refused_on_answered_question() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "will be answered", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();
    answer_q1(dir.path(), TOPIC);

    let err = run_ask(
        withdraw_req(Some(TOPIC), "Q-001", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("withdraw on an answered question must be refused");
    let msg = err.to_string();
    assert!(msg.contains("not open"), "expected a not-open refusal, got: {msg}");

    // And the answer must be untouched by the refused attempt.
    let q = parsed_q1(dir.path(), TOPIC);
    assert_eq!(q.status(), QuestionStatus::Answered);
}

#[test]
fn ask_withdraw_refused_on_already_dismissed_question() {
    let dir = tempdir().unwrap();
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "will be PI-dismissed", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();
    pi_dismiss_q1(dir.path(), TOPIC);

    let err = run_ask(
        withdraw_req(Some(TOPIC), "Q-001", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .expect_err("withdraw on an already-dismissed question must be refused");
    let msg = err.to_string();
    assert!(msg.contains("not open"), "expected a not-open refusal, got: {msg}");

    // The PI's dismissal must remain attributed to the PI, not overwritten.
    let q = parsed_q1(dir.path(), TOPIC);
    assert_eq!(q.dismissed.as_ref().unwrap().actor, Some(DismissActor::Pi));
}

// ----------------------------------------------------------------------------
// Human-mode transition + prose — gate 3 of the v0.8.1 reporting-seam
// patch. Pre-patch, `--revise`/`--withdraw` hardcoded `transition:
// None`, so human output showed only the retained prose
// (`"revised: prompt"`, `"dismissed by agent: <reason>"`) with no
// `from → to`. Fixing that by mirroring `answer.rs`'s
// `Some((from_field, to_field))` would have been the wrong fix (see
// module docs) if it replaced `details_human` — `render_summary` now
// COMPOSES the two, so both must appear together.
// ----------------------------------------------------------------------------

#[test]
fn cmd_ask_revise_human_shows_transition_and_prose() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "original prompt", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let output = Command::new(common::umbod_bin())
        .args(["ask", "-t", TOPIC, "-i", "Q-001", "--revise", "revised prompt"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    assert!(
        output.status.success(),
        "revise must succeed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("open") && stdout.contains("\u{2192}"),
        "human summary must report the open \u{2192} open transition: {stdout}",
    );
    assert!(
        stdout.contains("revised: prompt"),
        "human summary must ALSO retain the revise prose: {stdout}",
    );
}

#[test]
fn cmd_ask_withdraw_human_shows_transition_and_prose() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "moot question", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let output = Command::new(common::umbod_bin())
        .args(["ask", "-t", TOPIC, "-i", "Q-001", "--withdraw", "no longer needed"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    assert!(
        output.status.success(),
        "withdraw must succeed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("open") && stdout.contains("dismissed"),
        "human summary must report the open \u{2192} dismissed transition: {stdout}",
    );
    assert!(
        stdout.contains("dismissed by agent: no longer needed"),
        "human summary must ALSO retain the withdraw prose: {stdout}",
    );
}

// ----------------------------------------------------------------------------
// `--json` shape — gate 4 of the v0.8.1 reporting-seam patch: `ask`'s
// own AskOutput / AskMutationOutput schemas must stay byte-for-byte the
// same key set after render_summary's human/LLM branches learned to
// compose `transition` with `details_human` (ask.rs's `if
// matches!(mode, OutputMode::Json)` branch is untouched code, but this
// asserts it, rather than leaving the guarantee to inspection).
// ----------------------------------------------------------------------------

#[test]
fn cmd_ask_json_create_shape_unchanged() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));

    let output = Command::new(common::umbod_bin())
        .args(["--json", "ask", "-t", TOPIC, "json shape question?"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    assert!(
        output.status.success(),
        "create must succeed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout must be valid JSON");
    let obj = v.as_object().expect("AskOutput must serialize as a JSON object");
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["priority", "q_id", "topic"],
        "AskOutput's key set must be exactly {{q_id, topic, priority}}; got {v}"
    );
    assert_eq!(v["q_id"], "Q-001");
    assert_eq!(v["topic"], TOPIC);
    assert_eq!(v["priority"], "soft");
}

#[test]
fn cmd_ask_json_revise_shape_unchanged() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "original prompt", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let output = Command::new(common::umbod_bin())
        .args(["--json", "ask", "-t", TOPIC, "-i", "Q-001", "--revise", "revised prompt"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    assert!(
        output.status.success(),
        "revise must succeed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout must be valid JSON");
    let obj = v.as_object().expect("AskMutationOutput must serialize as a JSON object");
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["detail", "from", "mode", "q_id", "to", "topic"],
        "AskMutationOutput's key set must be exactly {{q_id, topic, mode, from, to, detail}}; got {v}"
    );
    assert_eq!(v["mode"], "revise");
    assert_eq!(v["from"], "open");
    assert_eq!(v["to"], "open");
}

#[test]
fn cmd_ask_json_withdraw_shape_unchanged() {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    make_topic(dir.path(), TOPIC, &common::default_status(TOPIC, TopicState::Active));
    run_ask(
        create_req(Some(TOPIC), "moot question", None),
        dir.path(),
        OutputMode::Human,
        &ColorConfig::disabled(),
    )
    .unwrap();

    let output = Command::new(common::umbod_bin())
        .args(["--json", "ask", "-t", TOPIC, "-i", "Q-001", "--withdraw", "no longer needed"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    assert!(
        output.status.success(),
        "withdraw must succeed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout must be valid JSON");
    let obj = v.as_object().expect("AskMutationOutput must serialize as a JSON object");
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["detail", "from", "mode", "q_id", "to", "topic"],
        "AskMutationOutput's key set must be exactly {{q_id, topic, mode, from, to, detail}}; got {v}"
    );
    assert_eq!(v["mode"], "withdraw");
    assert_eq!(v["from"], "open");
    assert_eq!(v["to"], "dismissed");
}

// ----------------------------------------------------------------------------
// Clap arity table — retired/illegal argument shapes, all exit 2
// ----------------------------------------------------------------------------

fn ask_exit_code(args: &[&str]) -> Option<i32> {
    Command::new(common::umbod_bin())
        .arg("ask")
        .args(args)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first")
        .status
        .code()
}

#[test]
fn cmd_ask_arity_revise_without_id_rejected_by_clap() {
    assert_eq!(
        ask_exit_code(&["-t", "alpha", "--revise", "new prompt"]),
        Some(2),
        "clap must reject --revise without -i"
    );
}

#[test]
fn cmd_ask_arity_withdraw_without_id_rejected_by_clap() {
    assert_eq!(
        ask_exit_code(&["-t", "alpha", "--withdraw"]),
        Some(2),
        "clap must reject --withdraw without -i"
    );
}

#[test]
fn cmd_ask_arity_hard_conflicts_with_withdraw() {
    // `--hard` is a shorthand for `--priority hard`; a withdrawal carries
    // no priority, so BOTH spellings must be rejected with `--withdraw`
    // (not just `--priority`). Without this, `--hard --withdraw` was
    // silently accepted and the `--hard`-resolved priority dropped.
    assert_eq!(
        ask_exit_code(&["-t", "alpha", "--withdraw", "-i", "Q-001", "--hard", "reason"]),
        Some(2),
        "clap must reject --hard together with --withdraw"
    );
}

#[test]
fn cmd_ask_arity_id_in_create_mode_rejected_by_clap() {
    assert_eq!(
        ask_exit_code(&["-t", "alpha", "-i", "Q-001", "some text"]),
        Some(2),
        "clap must reject -i without --revise/--withdraw"
    );
}

#[test]
fn cmd_ask_arity_retired_positional_grammar_exits_2() {
    assert_eq!(
        ask_exit_code(&["alpha", "some text"]),
        Some(2),
        "the retired `ask <topic> <text>` positional grammar must exit 2"
    );
}

#[test]
fn cmd_ask_arity_create_mode_requires_text() {
    assert_eq!(
        ask_exit_code(&["-t", "alpha"]),
        Some(2),
        "create mode without TEXT must be rejected by clap"
    );
}
