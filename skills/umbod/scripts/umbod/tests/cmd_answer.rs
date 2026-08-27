//! Integration tests for `umbod answer -t PATTERN -i ID [TEXT]
//! [--replace|--add|--dismiss|--clear]`.
//!
//! This is the real successor to the deleted
//! `cmd_questions_overwrite_append_conflict` test (which only exercised
//! clap's unrecognized-arg error and would have passed vacuously):
//! every test here drives [`run_answer_to`] against a real `QUESTIONS.md`
//! fixture and asserts either the on-disk file content or the
//! `MutationOutcome`'s truthful `from`/`to` transition (or both).
//!
//! Tests cover:
//! - the default fill mode writes a signed answer body and reports
//!   `open → answered` (content + transition, not just the count bump);
//! - a table-driven matrix proves every `Mutation` × from-state pair
//!   reports the correct transition, including `--clear`'s
//!   dismissal-first precedence;
//! - handler-level refusals (`TEXT` required/forbidden) and the
//!   `apply_mutation`-native target-state refusals surfaced through
//!   `map_questions_error` (already-dismissed, nothing-to-clear,
//!   already-answered, nothing-to-replace, nothing-to-add) — `--replace`
//!   and `--add` are each tested in BOTH directions (refused on a fully
//!   open question, still succeeding on an already-answered one), since
//!   a refusal-only test cannot catch an over-broad guard;
//! - `--clear` on a dismissed-and-answered question names the answer it
//!   reveals in `detail`; on a dismissed-and-unanswered question it does
//!   not;
//! - `-t` pattern ambiguity lists every candidate;
//! - the off-main branch-alignment refusal.

mod common;

use std::process::Command;

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use serde_json::Value;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::pi::answer::run_answer_to;
use umbod::state::TopicState;
use umbod::ux::color::ColorConfig;

/// Lay out `alpha` (and, when `extra_slug` is set, a second topic) under
/// a fresh repo with one commit on `main`, then commit the fixture
/// files. Returns `(tempdir, project_root)` — the caller must keep the
/// `TempDir` alive for the test's duration.
fn setup(questions_md: &str) -> (tempfile::TempDir, PathBuf) {
    setup_with_extra_topic(questions_md, None)
}

fn setup_with_extra_topic(
    questions_md: &str,
    extra_slug: Option<&str>,
) -> (tempfile::TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let _repo = common::init_repo_with_main_commit(dir.path());
    make_topic(dir.path(), "alpha", questions_md);
    if let Some(slug) = extra_slug {
        make_topic(dir.path(), slug, questions_md);
    }
    common::commit_workdir(dir.path(), "seed topic fixtures");
    let root = dir.path().to_path_buf();
    (dir, root)
}

fn make_topic(root: &Path, slug: &str, questions_md: &str) {
    let topic_dir = root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let yaml = serde_yaml::to_string(&common::default_status(slug, TopicState::Active)).unwrap();
    fs::write(
        topic_dir.join("STATUS.md"),
        format!("---\n{yaml}---\n{slug}: synthetic test topic.\n"),
    )
    .unwrap();
    fs::write(topic_dir.join("INTENT.md"), "# Brief\n\nbody\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "# Inbox\n").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), questions_md).unwrap();
}

fn read_questions(root: &Path, slug: &str) -> String {
    fs::read_to_string(root.join("__threads__").join(slug).join("QUESTIONS.md")).unwrap()
}

/// Checkout a fresh branch named `name` from the current `HEAD` (e.g.
/// `topic/alpha`) to simulate the runtime-spawned per-topic worktree
/// HEAD position, for the off-main branch-alignment refusal test.
fn checkout_new_branch(root: &Path, name: &str) {
    let repo = Repository::open(root).expect("open project repo");
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch(name, &head_commit, false).expect("create branch");
    repo.set_head(&format!("refs/heads/{name}")).expect("set HEAD");
    let mut co = git2::build::CheckoutBuilder::new();
    co.force();
    repo.checkout_head(Some(&mut co)).expect("checkout HEAD");
}

#[allow(clippy::too_many_arguments)]
fn run_answer_str(
    root: &Path,
    topic: &str,
    id: &str,
    text: Option<&str>,
    replace: bool,
    add: bool,
    dismiss: bool,
    clear: bool,
    mode: OutputMode,
) -> anyhow::Result<String> {
    let mut buf: Vec<u8> = Vec::new();
    run_answer_to(
        topic,
        id,
        text,
        replace,
        add,
        dismiss,
        clear,
        root,
        mode,
        &ColorConfig::disabled(),
        &mut buf,
    )?;
    Ok(String::from_utf8(buf).unwrap())
}

const FIX_OPEN: &str = "\
# Questions

## Q-001 dtype budget?
*asked: cycle-001*
*answer:*
";

const FIX_ANSWERED: &str = "\
# Questions

## Q-001 dtype budget?
*asked: cycle-001*
*answer:* use float32 \u{2014} PI, 2026-01-01
";

const FIX_DISMISSED_UNANSWERED: &str = "\
# Questions

## Q-001 dtype budget?
*asked: cycle-001*
*dismissed: superseded by Q-010 \u{2014} PI, 2026-01-01*
*answer:*
";

const FIX_DISMISSED_ANSWERED: &str = "\
# Questions

## Q-001 dtype budget?
*asked: cycle-001*
*dismissed: superseded by Q-010 \u{2014} PI, 2026-01-01*
*answer:* use float32 \u{2014} PI, 2026-01-01
";

// ===========================================================================
// Content + transition — the real successor to the deleted vacuous test
// ===========================================================================

#[test]
fn cmd_answer_fill_open_writes_signed_body() {
    let (_dir, root) = setup(FIX_OPEN);

    let out = run_answer_str(
        &root,
        "alpha",
        "Q-001",
        Some("use float32"),
        false,
        false,
        false,
        false,
        OutputMode::Human,
    )
    .expect("fill-open must succeed");
    assert!(
        out.contains("open") && out.contains("answered"),
        "human summary must report the transition: {out}",
    );

    let body = read_questions(&root, "alpha");
    assert!(
        body.contains("*answer:* use float32 \u{2014} PI, "),
        "answer body must be written and signed with the PI actor: {body}",
    );
}

/// Gate 2 of the v0.8.1 reporting-seam patch: `--clear` on a
/// dismissed-AND-answered question must show BOTH the truthful
/// `dismissed → answered` transition AND the `"cleared dismissal"`
/// detail in human output — pre-patch, `render_summary`'s human branch
/// replaced `details_human` with the coloured transition whenever
/// `transition` was `Some`, silently dropping the detail.
#[test]
fn cmd_answer_clear_human_shows_transition_and_detail() {
    let (_dir, root) = setup(FIX_DISMISSED_ANSWERED);

    let out = run_answer_str(
        &root,
        "alpha",
        "Q-001",
        None,
        false,
        false,
        false,
        true,
        OutputMode::Human,
    )
    .expect("clear must succeed");
    assert!(
        out.contains("dismissed") && out.contains("answered"),
        "human summary must report the dismissed \u{2192} answered transition: {out}",
    );
    assert!(
        out.contains("cleared dismissal"),
        "human summary must ALSO report the detail, not just the transition: {out}",
    );
}

#[test]
fn cmd_answer_json_reports_truthful_from_to() {
    let (_dir, root) = setup(FIX_OPEN);

    let out = run_answer_str(
        &root,
        "alpha",
        "Q-001",
        Some("use float32"),
        false,
        false,
        false,
        false,
        OutputMode::Json,
    )
    .expect("fill-open must succeed");
    let v: Value = serde_json::from_str(&out).expect("json parse");
    assert_eq!(v["ok"], true);
    assert_eq!(v["command"], "answer");
    assert_eq!(v["topic"], "alpha");
    assert_eq!(v["details"]["id"], "Q-001");
    assert_eq!(v["details"]["from"], "open");
    assert_eq!(v["details"]["to"], "answered");

    // Gate 4 of the v0.8.1 reporting-seam patch: the OkEnvelope's own
    // key set, and the `details` fragment's key set, must be exactly
    // what they were before `render_summary` learned to compose
    // `transition` with `details_human` — that refactor touches how the
    // human/LLM lines are built, never the JSON branch (it reads
    // `details_json` and never `transition`; see `render_summary`'s doc
    // comment).
    let mut envelope_keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    envelope_keys.sort_unstable();
    assert_eq!(envelope_keys, vec!["command", "details", "ok", "topic"]);
    let mut detail_keys: Vec<&str> = v["details"].as_object().unwrap().keys().map(String::as_str).collect();
    detail_keys.sort_unstable();
    assert_eq!(detail_keys, vec!["detail", "from", "id", "to"]);
    assert_eq!(v["details"]["detail"], "answer recorded");
}

// ===========================================================================
// Table-driven: Mutation × from-state transition matrix
// ===========================================================================

struct TransitionCase {
    label: &'static str,
    fixture: &'static str,
    text: Option<&'static str>,
    replace: bool,
    add: bool,
    dismiss: bool,
    clear: bool,
    expect_from: &'static str,
    expect_to: &'static str,
}

#[test]
fn cmd_answer_transition_matrix_covers_every_mutation_from_state_pair() {
    let cases = [
        TransitionCase {
            label: "fill open -> answered",
            fixture: FIX_OPEN,
            text: Some("use float32"),
            replace: false,
            add: false,
            dismiss: false,
            clear: false,
            expect_from: "open",
            expect_to: "answered",
        },
        TransitionCase {
            label: "replace answered -> answered",
            fixture: FIX_ANSWERED,
            text: Some("use bfloat16"),
            replace: true,
            add: false,
            dismiss: false,
            clear: false,
            expect_from: "answered",
            expect_to: "answered",
        },
        TransitionCase {
            label: "append answered -> answered",
            fixture: FIX_ANSWERED,
            text: Some("also consider fp16"),
            replace: false,
            add: true,
            dismiss: false,
            clear: false,
            expect_from: "answered",
            expect_to: "answered",
        },
        TransitionCase {
            label: "dismiss open -> dismissed",
            fixture: FIX_OPEN,
            text: Some("no longer relevant"),
            replace: false,
            add: false,
            dismiss: true,
            clear: false,
            expect_from: "open",
            expect_to: "dismissed",
        },
        TransitionCase {
            label: "dismiss answered -> dismissed",
            fixture: FIX_ANSWERED,
            text: Some("superseded"),
            replace: false,
            add: false,
            dismiss: true,
            clear: false,
            expect_from: "answered",
            expect_to: "dismissed",
        },
        TransitionCase {
            label: "clear dismissed(unanswered) -> open (dismissal-first)",
            fixture: FIX_DISMISSED_UNANSWERED,
            text: None,
            replace: false,
            add: false,
            dismiss: false,
            clear: true,
            expect_from: "dismissed",
            expect_to: "open",
        },
        TransitionCase {
            label: "clear dismissed(answered) -> answered (dismissal-first)",
            fixture: FIX_DISMISSED_ANSWERED,
            text: None,
            replace: false,
            add: false,
            dismiss: false,
            clear: true,
            expect_from: "dismissed",
            expect_to: "answered",
        },
        TransitionCase {
            label: "clear answered(no dismissal) -> open",
            fixture: FIX_ANSWERED,
            text: None,
            replace: false,
            add: false,
            dismiss: false,
            clear: true,
            expect_from: "answered",
            expect_to: "open",
        },
    ];

    for case in cases {
        let (_dir, root) = setup(case.fixture);
        let out = run_answer_str(
            &root,
            "alpha",
            "Q-001",
            case.text,
            case.replace,
            case.add,
            case.dismiss,
            case.clear,
            OutputMode::Json,
        )
        .unwrap_or_else(|e| panic!("case `{}` failed: {e}", case.label));
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            v["details"]["from"].as_str(),
            Some(case.expect_from),
            "case `{}`: from mismatch, got {out}",
            case.label,
        );
        assert_eq!(
            v["details"]["to"].as_str(),
            Some(case.expect_to),
            "case `{}`: to mismatch, got {out}",
            case.label,
        );
    }
}

// ===========================================================================
// Refusals — handler-level (arg shape, …)
// ===========================================================================

#[test]
fn cmd_answer_text_required_unless_dismiss_or_clear() {
    let (_dir, root) = setup(FIX_OPEN);
    let err = run_answer_str(&root, "alpha", "Q-001", None, false, false, false, false, OutputMode::Human)
        .expect_err("TEXT must be required for the default fill mode");
    assert!(err.to_string().contains("TEXT is required"), "unexpected message: {err}");
}

#[test]
fn cmd_answer_text_forbidden_with_clear() {
    let (_dir, root) = setup(FIX_ANSWERED);
    let err = run_answer_str(&root, "alpha", "Q-001", Some("oops"), false, false, false, true, OutputMode::Human)
        .expect_err("TEXT must be forbidden with --clear");
    assert!(err.to_string().contains("forbidden with --clear"), "unexpected message: {err}");
}

// ===========================================================================
// Refusals — surfaced from `apply_mutation` via `map_questions_error`
// ===========================================================================

#[test]
fn cmd_answer_replace_on_open_question_refused_nothing_to_replace() {
    // Moved here (was miscategorized as "handler-level") in the
    // v0.8.1 mutation-preconditions leaf: the "nothing to replace"
    // check is now a target-state precondition inside `apply_mutation`
    // itself (`QuestionsError::NothingToReplace`), not a handler-level
    // pre-parse in `answer.rs`.
    let (_dir, root) = setup(FIX_OPEN);
    let err = run_answer_str(&root, "alpha", "Q-001", Some("text"), true, false, false, false, OutputMode::Human)
        .expect_err("--replace on an open question must refuse");
    assert!(
        err.to_string().contains("nothing to replace"),
        "unexpected message: {err}",
    );
}

#[test]
fn cmd_answer_replace_on_answered_question_succeeds() {
    // Success direction for the refusal above: --replace must still
    // work on a question that already has an answer to overwrite. A
    // guard that refused unconditionally would pass the refusal test
    // above while breaking this one.
    let (_dir, root) = setup(FIX_ANSWERED);
    let out = run_answer_str(&root, "alpha", "Q-001", Some("bfloat16"), true, false, false, false, OutputMode::Json)
        .expect("--replace on an answered question must succeed");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["details"]["from"], "answered");
    assert_eq!(v["details"]["to"], "answered");

    let body = read_questions(&root, "alpha");
    assert!(body.contains("bfloat16"), "new answer must be written: {body}");
    assert!(!body.contains("use float32"), "old answer must be replaced: {body}");
}

#[test]
fn cmd_answer_add_on_open_question_refused_nothing_to_add() {
    // The mirror bug this leaf fixes: `--add` on a fully-open question
    // used to silently act as a plain fill (reporting `open ->
    // answered`) instead of refusing. Now surfaced via
    // `QuestionsError::NothingToAppend`.
    let (_dir, root) = setup(FIX_OPEN);
    let err = run_answer_str(&root, "alpha", "Q-001", Some("text"), false, true, false, false, OutputMode::Human)
        .expect_err("--add on a fully-open question must refuse");
    let msg = err.to_string();
    assert!(msg.contains("nothing to add to"), "unexpected message: {msg}");
    assert!(msg.contains("--add"), "hint must name the real flag: {msg}");
}

#[test]
fn cmd_answer_add_on_answered_question_succeeds() {
    // Success direction for the refusal above: --add must still work
    // (and actually append, not just avoid erroring) on a question
    // that already has an answer.
    let (_dir, root) = setup(FIX_ANSWERED);
    let out = run_answer_str(&root, "alpha", "Q-001", Some("also consider fp16"), false, true, false, false, OutputMode::Json)
        .expect("--add on an answered question must succeed");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["details"]["from"], "answered");
    assert_eq!(v["details"]["to"], "answered");

    let body = read_questions(&root, "alpha");
    assert!(body.contains("use float32"), "original answer must remain: {body}");
    assert!(body.contains("also consider fp16"), "appended text must be present: {body}");
}

#[test]
fn cmd_answer_dismiss_on_already_dismissed_refused() {
    let (_dir, root) = setup(FIX_DISMISSED_UNANSWERED);
    let err = run_answer_str(&root, "alpha", "Q-001", Some("again"), false, false, true, false, OutputMode::Human)
        .expect_err("--dismiss on an already-dismissed question must refuse");
    assert!(err.to_string().contains("already dismissed"), "unexpected message: {err}");
}

#[test]
fn cmd_answer_clear_on_fully_open_refused_nothing_to_clear() {
    let (_dir, root) = setup(FIX_OPEN);
    let err = run_answer_str(&root, "alpha", "Q-001", None, false, false, false, true, OutputMode::Human)
        .expect_err("--clear on a fully-open question must refuse");
    assert!(err.to_string().contains("nothing to clear"), "unexpected message: {err}");
}

#[test]
fn cmd_answer_fill_on_already_answered_refused() {
    let (_dir, root) = setup(FIX_ANSWERED);
    let err = run_answer_str(&root, "alpha", "Q-001", Some("text"), false, false, false, false, OutputMode::Human)
        .expect_err("the default fill mode on an already-answered question must refuse");
    let msg = err.to_string();
    assert!(msg.contains("already has an answer"), "unexpected message: {msg}");
    // The remediation hint must name the ACTUAL `umbod answer` flags
    // (--replace / --add), never the retired --overwrite / --append.
    assert!(msg.contains("--replace") && msg.contains("--add"), "hint must name real flags: {msg}");
    assert!(!msg.contains("--overwrite") && !msg.contains("--append"), "hint names retired flags: {msg}");
}

// ===========================================================================
// --clear on dismissed-and-answered: names the revealed answer
// ===========================================================================

#[test]
fn cmd_answer_clear_dismissed_and_answered_names_revealed_answer() {
    let (_dir, root) = setup(FIX_DISMISSED_ANSWERED);
    let out = run_answer_str(&root, "alpha", "Q-001", None, false, false, false, true, OutputMode::Json)
        .expect("--clear on a dismissed-and-answered question must succeed");
    let v: Value = serde_json::from_str(&out).unwrap();
    let detail = v["details"]["detail"].as_str().unwrap();
    assert!(
        detail.contains("revealed existing answer"),
        "detail must name the answer the dismissal was hiding: {detail}",
    );
}

#[test]
fn cmd_answer_clear_dismissed_and_unanswered_detail_omits_revealed_wording() {
    let (_dir, root) = setup(FIX_DISMISSED_UNANSWERED);
    let out = run_answer_str(&root, "alpha", "Q-001", None, false, false, false, true, OutputMode::Json)
        .expect("--clear on a dismissed-and-unanswered question must succeed");
    let v: Value = serde_json::from_str(&out).unwrap();
    let detail = v["details"]["detail"].as_str().unwrap();
    assert!(
        !detail.contains("revealed"),
        "an unanswered dismissal must not claim to reveal anything: {detail}",
    );
}

// ===========================================================================
// -t pattern resolution
// ===========================================================================

#[test]
fn cmd_answer_ambiguous_topic_pattern_lists_every_candidate() {
    let (_dir, root) = setup_with_extra_topic(FIX_OPEN, Some("alphabeta"));
    let err = run_answer_str(&root, "alph", "Q-001", Some("text"), false, false, false, false, OutputMode::Human)
        .expect_err("a pattern matching two topics must refuse as ambiguous");
    common::expect_refused(&err);
    let msg = err.to_string();
    assert!(msg.contains("alpha"), "candidate `alpha` missing from message: {msg}");
    assert!(msg.contains("alphabeta"), "candidate `alphabeta` missing from message: {msg}");
    assert!(msg.contains("ambiguous"), "message must name the ambiguity: {msg}");
}

#[test]
fn cmd_answer_exact_slug_never_ambiguous_even_as_a_substring() {
    // "alpha" is an exact slug AND a substring of "alphabeta" — the
    // exact-match short-circuit in `resolve_topic_pattern` must still
    // resolve directly, matching `umbod questions`'s permissive
    // pattern-matching semantics being intentionally stricter here.
    let (_dir, root) = setup_with_extra_topic(FIX_OPEN, Some("alphabeta"));
    let out = run_answer_str(&root, "alpha", "Q-001", Some("text"), false, false, false, false, OutputMode::Human)
        .expect("exact slug `alpha` must resolve without ambiguity");
    assert!(out.contains("alpha"), "summary must name the resolved topic: {out}");
}

#[test]
fn cmd_answer_unknown_topic_pattern_not_found() {
    let (_dir, root) = setup(FIX_OPEN);
    let err = run_answer_str(&root, "ghost", "Q-001", Some("text"), false, false, false, false, OutputMode::Human)
        .expect_err("an unmatched pattern must refuse");
    common::expect_not_found(&err);
    assert!(err.to_string().contains("no topic matches"), "unexpected message: {err}");
}

#[test]
fn cmd_answer_id_pattern_is_exact_not_glob() {
    // `-i` on `umbod answer` is an EXACT id (unpadded forms canonicalize
    // the same way `umbod ask` mints ids) — never a glob/prefix pattern
    // like `umbod questions`'s `-i`.
    let (_dir, root) = setup(FIX_OPEN);
    let out = run_answer_str(&root, "alpha", "Q-1", Some("use float32"), false, false, false, false, OutputMode::Json)
        .expect("unpadded id `Q-1` must canonicalize to `Q-001`");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["details"]["id"], "Q-001");
}

// ===========================================================================
// Branch-alignment gate
// ===========================================================================

#[test]
fn cmd_answer_off_main_refused() {
    let (_dir, root) = setup(FIX_OPEN);
    checkout_new_branch(&root, "topic/alpha");

    let err = run_answer_str(&root, "alpha", "Q-001", Some("text"), false, false, false, false, OutputMode::Human)
        .expect_err("umbod answer off the working branch must refuse");
    let msg = err.to_string();
    assert!(msg.contains("must run on"), "unexpected message: {msg}");
    assert!(msg.contains("main"), "message must name the expected branch: {msg}");
}

// ----------------------------------------------------------------------------
// Clap arity — the documented `2 (argument parser)` claim.
//
// Distinct from `E_SCHEMA`, which is also exit 2: clap rejects the value before
// any handler runs, so no `UmbodError` is ever constructed and no
// `error[<code>]:` prefix appears on stderr. That prefix is the only reliable
// discriminator between the two senses of 2 (see `docs/cli.md` §3), so these
// tests assert BOTH the code and the absence of that prefix.
// ----------------------------------------------------------------------------

fn answer_clap_probe(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(common::umbod_bin())
        .arg("answer")
        .args(args)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn cmd_answer_conflicting_mode_flags_rejected_by_clap() {
    let (code, stderr) = answer_clap_probe(&["alpha", "-i", "q1", "--replace", "x", "--dismiss"]);
    assert_eq!(code, Some(2), "clap must reject two mode flags together; stderr={stderr}");
    assert!(
        !stderr.contains("error[E_"),
        "a clap usage error must NOT carry an error[<code>] prefix — that would mean it \
         reached the UmbodError taxonomy; stderr={stderr}"
    );
}
