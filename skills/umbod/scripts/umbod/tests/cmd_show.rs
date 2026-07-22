//! Integration tests for `umbod show <topic>`.
//!
//! Covers the inbox-ack id surfacing contract introduced by the
//! `umbod_ux/00-inbox_ack_item_ids` notice: the JSON payload must
//! expose every INBOX entry's SHA-256 id so the LLM can pass it
//! straight back to `umbod inbox-ack --items <id>`, and the human
//! mode must prefix each entry with the 7-hex-char short id so the
//! agent can grep without parsing JSON.
//!
//! Also covers Step 3 of the umbod-output-ux sweep: all three output
//! modes (JSON, human, LLM) derive from `ShowView`; human and LLM
//! output go through the shared renderers.

use std::fs;
use std::path::Path;

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::OutputMode;
use umbod::commands::llm::inbox_ack::entry_digest;
use umbod::commands::pi::show::run_show_to;
use umbod::topics::{append_inbox, enumerate_topics};
use umbod::ux::color::ColorConfig;

/// Init a tempdir as a git repo with a single `main` commit so
/// `enumerate_topics` and downstream commands have a real repo to
/// resolve against. Mirrors the helper in `cmd_wake_diff.rs` but
/// kept local so this file is self-contained.
fn init_repo_with_main_commit(dir: &Path) -> Repository {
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
            let mut branch = repo.find_branch(&name, git2::BranchType::Local).unwrap();
            branch.rename("main", false).unwrap();
            repo.set_head("refs/heads/main").unwrap();
        }
    }
    repo
}

/// Scaffold a topic at `<project>/__threads__/<slug>/` with the
/// canonical four PI files. Mirrors `cmd_wake_diff.rs` for
/// cross-test consistency.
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

/// Append two real-shaped INBOX entries via the topic helper, then
/// return the topic root for downstream assertions.
fn topic_with_two_inbox_entries(dir: &Path, slug: &str) {
    scaffold_topic_in_main(dir, slug);
    let topic = enumerate_topics(dir)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .unwrap();
    append_inbox(&topic, "ts-1\nfirst entry body\n\n").unwrap();
    append_inbox(&topic, "ts-2\nsecond entry body\n\n").unwrap();
}

#[test]
fn show_json_includes_inbox_entries_with_ids() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    topic_with_two_inbox_entries(dir.path(), "alpha");

    let mut buf: Vec<u8> = Vec::new();
    run_show_to(dir.path(), "alpha", OutputMode::Json, &ColorConfig::disabled(), &mut buf)
        .expect("show --json must succeed for a scaffolded topic");
    let stdout = String::from_utf8(buf).expect("show stdout must be UTF-8");
    let json: serde_json::Value =
        serde_json::from_str(&stdout).expect("show --json must emit valid JSON");

    let inbox = json
        .get("inbox")
        .and_then(|v| v.as_array())
        .expect("show JSON must include an `inbox` array");
    assert_eq!(
        inbox.len(),
        2,
        "two INBOX entries expected; got {json}",
    );
    for entry in inbox {
        let id = entry
            .get("id")
            .and_then(|v| v.as_str())
            .expect("entry must have a string id");
        assert_eq!(
            id.len(),
            64,
            "id must be 64-char SHA-256 hex; got `{id}`",
        );
        let full_text = entry
            .get("full_text")
            .and_then(|v| v.as_str())
            .expect("entry must have a string full_text");
        // Re-hash full_text and require byte-equality with id — the
        // contract that wake/show ids round-trip through inbox-ack.
        assert_eq!(
            entry_digest(full_text),
            id,
            "entry_digest(full_text) must equal id; entry={entry}",
        );
        assert!(
            entry.get("preview").and_then(|v| v.as_str()).is_some(),
            "entry must have a string preview; entry={entry}",
        );
    }
}

#[test]
fn show_human_includes_short_inbox_ids() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    topic_with_two_inbox_entries(dir.path(), "alpha");

    let mut buf: Vec<u8> = Vec::new();
    run_show_to(dir.path(), "alpha", OutputMode::Human, &ColorConfig::disabled(), &mut buf)
        .expect("show (human) must succeed for a scaffolded topic");
    let stdout = String::from_utf8(buf).expect("show stdout must be UTF-8");

    // Recompute the expected short ids from the on-disk INBOX and
    // assert each appears as `[ID <7hex>…]` somewhere in the human
    // output. Using entry_digest here is the same byte-equality
    // contract as the JSON test, exercised through the human path.
    let inbox_text = fs::read_to_string(
        dir.path()
            .join("__threads__")
            .join("alpha")
            .join("INBOX.md"),
    )
    .unwrap();
    let entries = umbod::commands::llm::inbox_ack::split_entries(&inbox_text);
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        let id = entry_digest(entry);
        // INDEX: `entry_digest` always returns 64-char ASCII hex; the
        // 7-char prefix is the canonical short form.
        let short = &id[..7];
        let needle = format!("[ID {short}…]");
        assert!(
            stdout.contains(&needle),
            "human show must include `{needle}`; got:\n{stdout}",
        );
    }

    // Sanity: an Inbox section heading is present (canon Title Case).
    assert!(
        stdout.contains("Inbox"),
        "human show must include the Inbox section; got:\n{stdout}",
    );

    // Canon compliance: no retired glyphs.
    for g in ["✓", "✗", "⚠", "⏸", "🔒"] {
        assert!(
            !stdout.contains(g),
            "human show must not emit retired glyph `{g}`; got:\n{stdout}",
        );
    }
}

#[test]
fn show_human_section_headings_present() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "beta");

    let mut buf: Vec<u8> = Vec::new();
    run_show_to(dir.path(), "beta", OutputMode::Human, &ColorConfig::disabled(), &mut buf)
        .expect("show (human) must succeed");
    let stdout = String::from_utf8(buf).expect("show stdout must be UTF-8");

    // Canon section headings (Title Case per spec).
    for heading in &["Status", "Intent", "Latest cycle", "Open questions", "Inbox", "Recent commits"] {
        assert!(
            stdout.contains(heading),
            "human show must include section heading `{heading}`; got:\n{stdout}",
        );
    }
}

#[test]
fn show_human_renders_blocked_for_open_hard_question() {
    // `Blocked` is no longer persisted (nothing writes it now): an
    // `active` topic on disk with an open *hard* question must still
    // render as blocked, derived at render time.
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "gamma");
    fs::write(
        dir.path()
            .join("__threads__")
            .join("gamma")
            .join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 dtype budget?\n*asked: cycle-001*\n*priority: hard*\n*answer:*\n\n",
    )
    .unwrap();

    let mut buf: Vec<u8> = Vec::new();
    run_show_to(dir.path(), "gamma", OutputMode::Human, &ColorConfig::disabled(), &mut buf)
        .expect("show (human) must succeed for a topic with an open hard question");
    let stdout = String::from_utf8(buf).expect("show stdout must be UTF-8");

    assert!(
        stdout.contains("derived_state"),
        "human show must surface a derived_state row; got:\n{stdout}",
    );
    assert!(
        stdout.contains("blocked"),
        "an active topic with an open hard question must render blocked; got:\n{stdout}",
    );
    // The raw persisted state is left untouched alongside the overlay.
    assert!(
        stdout.contains("active"),
        "the persisted `state` row must still read active; got:\n{stdout}",
    );
}

#[test]
fn show_json_frontmatter_state_stays_persisted_when_blocked_derived() {
    // The top-level JSON `frontmatter.state` is the raw persisted FSM
    // state (a machine-readable contract); the derived-blocked overlay
    // is a render-time-only cue and must not perturb it.
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "delta");
    fs::write(
        dir.path()
            .join("__threads__")
            .join("delta")
            .join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 dtype budget?\n*asked: cycle-001*\n*priority: hard*\n*answer:*\n\n",
    )
    .unwrap();

    let mut buf: Vec<u8> = Vec::new();
    run_show_to(dir.path(), "delta", OutputMode::Json, &ColorConfig::disabled(), &mut buf)
        .expect("show --json must succeed");
    let stdout = String::from_utf8(buf).expect("show stdout must be UTF-8");
    let json: serde_json::Value = serde_json::from_str(&stdout).expect("valid JSON");
    assert_eq!(
        json["frontmatter"]["state"].as_str(),
        Some("active"),
        "frontmatter.state must stay the raw persisted state; got {json}",
    );
}

#[test]
fn show_llm_mode_is_uncoloured_and_has_topic_and_sections() {
    let dir = tempdir().unwrap();
    let _repo = init_repo_with_main_commit(dir.path());
    // Add a question so we can check it surfaces in LLM output.
    scaffold_topic_in_main(dir.path(), "llm-test");
    fs::write(
        dir.path()
            .join("__threads__")
            .join("llm-test")
            .join("QUESTIONS.md"),
        "# Questions\n\n## Q-001 Is the sky blue?\n*asked: cycle-001*\n*priority: hard*\n*answer:*\n\n",
    )
    .unwrap();

    let color = ColorConfig::disabled();
    let mut buf: Vec<u8> = Vec::new();
    run_show_to(dir.path(), "llm-test", OutputMode::Llm, &color, &mut buf)
        .expect("show --format llm must succeed");
    let stdout = String::from_utf8(buf).expect("show stdout must be UTF-8");

    // No ANSI colour bytes.
    assert!(
        !stdout.contains('\x1b'),
        "LLM show must not contain ANSI escapes; got:\n{stdout:?}",
    );
    // Topic appears as the title.
    assert!(
        stdout.contains("llm-test"),
        "LLM show must include the topic slug; got:\n{stdout}",
    );
    // Section labels use `## ` prefix per LlmRenderer contract.
    assert!(
        stdout.contains("## Status"),
        "LLM show must include `## Status` section; got:\n{stdout}",
    );
    assert!(
        stdout.contains("## Open questions"),
        "LLM show must include open-questions section; got:\n{stdout}",
    );
    // The open question itself must appear.
    assert!(
        stdout.contains("Q-001"),
        "LLM show must surface the open question id; got:\n{stdout}",
    );
}
