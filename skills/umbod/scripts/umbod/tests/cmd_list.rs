//! Integration tests for `umbod list` — the top rung of the `list` →
//! `status` → `show` zoom ladder.
//!
//! Every test spawns the compiled binary (via `common::umbod_bin`) and
//! sets `UMBOD_CONFIG_DIR` on the *child process's* environment, exactly
//! as `tests/cmd_project.rs` does, so each test gets its own scratch
//! registry isolated from every other test and from the real
//! `~/.config/umbod/projects.toml`.
//!
//! Fixture projects are built from the existing `tests/common` topic
//! helpers (`arrange_topic`, `force_state`) rather than hand-writing
//! `STATUS.md` — `arrange_topic` shells out to `git`/`umbod init` for
//! the first topic in a project; additional topics in the same project
//! are added with `umbod::commands::pi::init::run_init` directly
//! (mirrors what `arrange_topic` itself calls). `QUESTIONS.md` is
//! written by hand for the "give this topic an open question" fixtures
//! — there is no shared helper for that, and `tests/cmd_dashboard.rs`
//! does the same thing directly.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::tempdir;

use common::{arrange_topic, force_state, umbod_bin};
use umbod::cli::OutputMode;
use umbod::commands::pi::init::run_init;
use umbod::state::TopicState;
use umbod::ux::color::ColorConfig;

/// Spawn `umbod <args>` with `UMBOD_CONFIG_DIR` set to `config_dir` and
/// the given `cwd`. Mirrors `cmd_project.rs::run_umbod` /
/// `run_umbod_with_cwd`. Returns `(exit_code, stdout, stderr)`.
fn run_umbod(config_dir: &Path, cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(umbod_bin())
        .args(args)
        .current_dir(cwd)
        .env("UMBOD_CONFIG_DIR", config_dir)
        .output()
        .expect("failed to spawn umbod binary; run `cargo build` first");
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    (code, stdout, stderr)
}

/// Register `name` -> `path` in the registry under `config_dir` (run
/// from `cwd`, which is irrelevant here since `path` is always already
/// absolute).
fn register(config_dir: &Path, cwd: &Path, name: &str, path: &Path) {
    let (code, _out, err) = run_umbod(
        config_dir,
        cwd,
        &["project", name, "--add", path.to_str().unwrap(), "--confirm"],
    );
    assert_eq!(code, 0, "registering `{name}` at {} failed: {err}", path.display());
}

/// Write a single open SOFT question into `slug`'s `QUESTIONS.md` under
/// `project_root`. Mirrors `cmd_dashboard.rs`'s own hand-written
/// `QUESTIONS.md` fixture — there is no shared helper for this.
fn add_open_soft_question(project_root: &Path, slug: &str) {
    let path = project_root.join("__threads__").join(slug).join("QUESTIONS.md");
    fs::write(
        &path,
        "# Questions\n\n## Q-001 Placeholder open question?\n*priority: soft*\n*answer:*\n\n",
    )
    .unwrap();
}

/// Write a single open HARD question into `slug`'s `QUESTIONS.md` under
/// `project_root` (same shape as [`add_open_soft_question`]).
fn add_open_hard_question(project_root: &Path, slug: &str) {
    let path = project_root.join("__threads__").join(slug).join("QUESTIONS.md");
    fs::write(
        &path,
        "# Questions\n\n## Q-001 Placeholder open question?\n*priority: hard*\n*answer:*\n\n",
    )
    .unwrap();
}

/// Scaffold an additional topic in an already-`arrange_topic`-ed
/// project (real `umbod init`, same underlying call `arrange_topic`
/// itself makes for the first topic).
fn init_topic(project_root: &Path, slug: &str) {
    run_init(slug, project_root, OutputMode::Human, &ColorConfig::disabled()).expect("init");
}

// ---------------------------------------------------------------------------
// 1. Empty registry
// ---------------------------------------------------------------------------

#[test]
fn list_empty_registry_hints_discover() {
    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list"]);
    assert_eq!(code, 0, "empty-registry list must exit 0: {stderr}");
    assert!(
        stdout.contains("umbod discover") && stdout.contains("--recursive"),
        "empty registry must hint at `umbod discover <path> --recursive`: {stdout}"
    );

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let value: Value = serde_json::from_str(stdout.trim()).expect("valid JSON");
    assert_eq!(value, serde_json::json!([]), "empty registry JSON must be []: {stdout}");
}

// ---------------------------------------------------------------------------
// 2/3. needs-you counting: soft question, exclusions, and the
//      needs-pi-review + open-question no-double-count case
// ---------------------------------------------------------------------------

#[test]
fn list_needs_you_counts_soft_question_and_excludes_paused_closed() {
    let Some((_dir, root)) = arrange_topic("active-no-q") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    // `umbod init`'s own default state is `needs-pi-review` (awaiting
    // the PI's read of a fresh brief), NOT `active` — so both `active`
    // fixtures below need an explicit `force_state` to `Active`, same
    // as every other non-default state.

    // Scaffold every topic FIRST (each `umbod init` needs a clean
    // working tree), then apply every state/question mutation
    // afterward — `list` reads straight off disk and never requires a
    // clean tree, so the mutations below need no intervening commits.
    init_topic(&root, "active-soft-q");
    init_topic(&root, "needs-review");
    init_topic(&root, "stalled-topic");
    init_topic(&root, "paused-topic");
    init_topic(&root, "closed-topic");

    force_state(&root, "active-no-q", TopicState::Active);

    force_state(&root, "active-soft-q", TopicState::Active);
    add_open_soft_question(&root, "active-soft-q");

    force_state(&root, "needs-review", TopicState::NeedsPiReview);
    add_open_soft_question(&root, "needs-review");

    force_state(&root, "stalled-topic", TopicState::Stalled);
    force_state(&root, "paused-topic", TopicState::Paused);
    force_state(&root, "closed-topic", TopicState::Closed);

    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();
    register(config_dir.path(), cwd.path(), "alpha", &root);

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let rows: Value = serde_json::from_str(&stdout).expect("valid JSON");
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "alpha")
        .expect("alpha row present");
    assert_eq!(row["health"], "ok", "row: {row}");
    assert_eq!(row["open"], 5, "open must exclude the closed topic: {row}");
    assert_eq!(
        row["needs_you"], 3,
        "needs_you must count active+openQ, needs-pi-review, and stalled only \
         (never paused/closed): {row}"
    );
    // Stalled outranks every other state in the fixture (needs-pi-review,
    // active, paused, closed).
    assert_eq!(row["state"], "stalled", "rolled-up state: {row}");
}

/// The rolled-up `state` applies the hard-question overlay and ignores soft
/// questions: (a) an `active` topic with only a SOFT open question stays
/// `active` and beats a `pi-reviewed` sibling; (b) an `active` topic with
/// an open HARD question is effectively `blocked` and beats a
/// `needs-pi-review` sibling.
#[test]
fn list_state_overlay_counts_hard_not_soft_questions() {
    let Some((_dir_a, root_a)) = arrange_topic("a-main") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let Some((_dir_b, root_b)) = arrange_topic("b-main") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    init_topic(&root_a, "a-sibling");
    init_topic(&root_b, "b-sibling");

    force_state(&root_a, "a-main", TopicState::Active);
    add_open_soft_question(&root_a, "a-main");
    force_state(&root_a, "a-sibling", TopicState::PiReviewed);

    force_state(&root_b, "b-main", TopicState::Active);
    add_open_hard_question(&root_b, "b-main");
    force_state(&root_b, "b-sibling", TopicState::NeedsPiReview);

    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();
    register(config_dir.path(), cwd.path(), "soft-proj", &root_a);
    register(config_dir.path(), cwd.path(), "hard-proj", &root_b);

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let rows: Value = serde_json::from_str(&stdout).expect("valid JSON");
    let state_of = |name: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap_or_else(|| panic!("row {name} missing: {rows}"))["state"]
            .clone()
    };
    assert_eq!(state_of("soft-proj"), "active", "soft question must not block: {rows}");
    assert_eq!(state_of("hard-proj"), "blocked", "hard question must overlay blocked: {rows}");

    // Cross-command: `project --json` reports the same name -> state map.
    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["project", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let view: Value = serde_json::from_str(&stdout).expect("valid JSON");
    let entries = view["entries"].as_array().unwrap();
    for name in ["soft-proj", "hard-proj"] {
        let e = entries
            .iter()
            .find(|e| e["name"] == name)
            .unwrap_or_else(|| panic!("entry {name} missing: {view}"));
        assert_eq!(e["state"], state_of(name), "project and list disagree on `{name}`");
    }
}

#[test]
fn list_needs_you_counts_topic_once() {
    let Some((_dir, root)) = arrange_topic("dual-reason") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    force_state(&root, "dual-reason", TopicState::NeedsPiReview);
    add_open_soft_question(&root, "dual-reason");

    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();
    register(config_dir.path(), cwd.path(), "beta", &root);

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let rows: Value = serde_json::from_str(&stdout).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    let row = &arr[0];
    assert_eq!(row["open"], 1, "row: {row}");
    assert_eq!(
        row["needs_you"], 1,
        "a needs-pi-review topic that ALSO has an open question must count ONCE, not twice: {row}"
    );
}

// ---------------------------------------------------------------------------
// 4. Unhealthy projects never abort the whole list
// ---------------------------------------------------------------------------

#[test]
fn list_unhealthy_projects_do_not_abort() {
    let Some((_ok_dir, ok_root)) = arrange_topic("healthy-topic") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let Some((_unreadable_dir, unreadable_root)) = arrange_topic("bad-topic") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };

    let missing_dir = tempdir().unwrap();
    fs::create_dir_all(missing_dir.path().join("__threads__")).unwrap();
    let missing_path = missing_dir.path().to_path_buf();

    let not_a_project_dir = tempdir().unwrap();
    fs::create_dir_all(not_a_project_dir.path().join("__threads__")).unwrap();
    let not_a_project_path = not_a_project_dir.path().to_path_buf();

    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();
    register(config_dir.path(), cwd.path(), "healthy", &ok_root);
    register(config_dir.path(), cwd.path(), "will-vanish", &missing_path);
    register(config_dir.path(), cwd.path(), "will-lose-threads", &not_a_project_path);
    register(config_dir.path(), cwd.path(), "will-corrupt", &unreadable_root);

    // Break each fixture AFTER registration — `project --add` itself
    // validates existence + `__threads__/`, so these must be arranged
    // post-hoc to reach `list`'s own health checks at all.
    // The healthy project's only topic is closed: the lowest-ranked state
    // still rolls up (it is not dropped as "nothing to show").
    force_state(&ok_root, "healthy-topic", TopicState::Closed);
    fs::remove_dir_all(&missing_path).unwrap();
    fs::remove_dir_all(not_a_project_path.join("__threads__")).unwrap();
    fs::write(
        unreadable_root.join("__threads__").join("bad-topic").join("STATUS.md"),
        "not valid frontmatter",
    )
    .unwrap();

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list"]);
    assert_eq!(code, 0, "one unhealthy project must never abort the whole list: {stderr}");
    assert!(stdout.contains("missing"), "{stdout}");
    assert!(stdout.contains("not-a-project"), "{stdout}");
    assert!(stdout.contains("unreadable"), "{stdout}");
    assert!(stdout.contains("warn:"), "expected a warn: callout: {stdout}");
    assert!(
        stdout.contains("--reassign") || stdout.contains("--remove"),
        "missing/not-a-project remedy must be named: {stdout}"
    );
    assert!(stdout.contains("validate"), "unreadable remedy must name `validate`: {stdout}");

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let rows: Value = serde_json::from_str(&stdout).unwrap();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 4, "all four rows must still appear: {stdout}");

    // `umbod project` shares the walk: it must not abort either, every
    // unhealthy entry reports `state: null` (key present), the closed-only
    // project reports `closed`, and both commands agree on every name.
    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["project", "--json"]);
    assert_eq!(code, 0, "project must not abort on a bad entry: {stderr}");
    let view: Value = serde_json::from_str(&stdout).unwrap();
    let entries = view["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 4, "all four entries must still appear: {stdout}");
    let entry_of = |name: &str| {
        entries.iter().find(|e| e["name"] == name).unwrap_or_else(|| panic!("{name}: {stdout}"))
    };
    for name in ["will-vanish", "will-lose-threads", "will-corrupt"] {
        let e = entry_of(name);
        assert!(e.get("state").is_some_and(Value::is_null), "`{name}` state must be null: {e}");
    }
    assert_eq!(entry_of("healthy")["state"], "closed", "closed-only project must roll up to closed");
    for row in rows {
        let name = row["name"].as_str().unwrap();
        assert_eq!(entry_of(name)["state"], row["state"], "project and list disagree on `{name}`");
    }
}

// ---------------------------------------------------------------------------
// 5. `(here)` marker: cwd, --project, and the not-a-project-cwd case
// ---------------------------------------------------------------------------

#[test]
fn list_marks_here_from_cwd() {
    let Some((_dir, root)) = arrange_topic("here-topic-a") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let config_dir = tempdir().unwrap();
    let unrelated_cwd = tempdir().unwrap();
    register(config_dir.path(), unrelated_cwd.path(), "gamma", &root);

    let (code, stdout, stderr) = run_umbod(config_dir.path(), &root, &["list"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains("(here)"),
        "running from inside the registered project's root must mark that row: {stdout}"
    );
}

#[test]
fn list_marks_here_from_a_subdirectory_of_the_project() {
    // The most ordinary place to stand is INSIDE a project — e.g. a
    // topic dir — not at its root; that must still mark the row.
    let Some((_dir, root)) = arrange_topic("here-topic-sub") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let config_dir = tempdir().unwrap();
    let unrelated_cwd = tempdir().unwrap();
    register(config_dir.path(), unrelated_cwd.path(), "subdir-proj", &root);

    let topic_dir = root.join("__threads__").join("here-topic-sub");
    let (code, stdout, stderr) = run_umbod(config_dir.path(), &topic_dir, &["list"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("subdir-proj (here)"), "a cwd inside the project must mark it: {stdout}");
}

#[test]
fn list_marks_only_the_deepest_enclosing_project() {
    // A project nested inside another: standing in the inner one marks
    // the inner row only, never its enclosing parent as well.
    let Some((_dir, outer)) = arrange_topic("here-topic-outer") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let inner = outer.join("nested").join("inner");
    fs::create_dir_all(inner.join("__threads__")).unwrap();
    let config_dir = tempdir().unwrap();
    let unrelated_cwd = tempdir().unwrap();
    register(config_dir.path(), unrelated_cwd.path(), "outer", &outer);
    register(config_dir.path(), unrelated_cwd.path(), "inner", &inner);

    let (code, stdout, stderr) = run_umbod(config_dir.path(), &inner, &["--json", "list"]);
    assert_eq!(code, 0, "{stderr}");
    let rows: Value = serde_json::from_str(&stdout).expect("list --json parses");
    let current = |name: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .map(|r| r["current"].clone())
    };
    assert_eq!(current("inner"), Some(Value::Bool(true)), "{stdout}");
    assert_eq!(current("outer"), Some(Value::Bool(false)), "{stdout}");
}

#[test]
fn list_marks_here_via_project_flag() {
    let Some((_dir, root)) = arrange_topic("here-topic-b") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let config_dir = tempdir().unwrap();
    let unrelated_cwd = tempdir().unwrap();
    register(config_dir.path(), unrelated_cwd.path(), "delta", &root);

    let (code, stdout, stderr) = run_umbod(
        config_dir.path(),
        unrelated_cwd.path(),
        &["--project", "delta", "list"],
    );
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains("(here)"),
        "`--project delta` from an unrelated cwd must mark delta's row: {stdout}"
    );
}

#[test]
fn list_cwd_outside_any_project_marks_no_row_without_error() {
    let Some((_dir, root)) = arrange_topic("here-topic-c") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let config_dir = tempdir().unwrap();
    let unrelated_cwd = tempdir().unwrap();
    register(config_dir.path(), unrelated_cwd.path(), "epsilon", &root);

    let (code, stdout, stderr) = run_umbod(config_dir.path(), unrelated_cwd.path(), &["list"]);
    assert_eq!(code, 0, "a cwd outside every registered project must not error: {stderr}");
    assert!(!stdout.contains("(here)"), "no row should be marked from an unrelated cwd: {stdout}");
}

#[test]
fn list_unknown_project_flag_is_notfound() {
    // An EXPLICIT `--project` the user got wrong is a user error, exactly
    // as on every other command — only an implicit cwd degrades to "no
    // `(here)` marker".
    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();

    let (code, _stdout, stderr) =
        run_umbod(config_dir.path(), cwd.path(), &["--project", "no-such-project", "list"]);
    assert_eq!(code, 4, "unknown --project must exit E_NOTFOUND (4): {stderr}");
}

#[test]
fn list_here_matches_through_symlink() {
    let Some((_dir, root)) = arrange_topic("symlinked-topic") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let config_dir = tempdir().unwrap();
    let unrelated_cwd = tempdir().unwrap();
    register(config_dir.path(), unrelated_cwd.path(), "zeta", &root);

    let link_parent = tempdir().unwrap();
    let link_path = link_parent.path().join("link-to-zeta");
    std::os::unix::fs::symlink(&root, &link_path).expect("symlink");

    let (code, stdout, stderr) = run_umbod(config_dir.path(), &link_path, &["list"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains("(here)"),
        "cwd reached via a symlink to the registered path must still mark that row \
         (canonicalised-path comparison): {stdout}"
    );
}

// ---------------------------------------------------------------------------
// 6. JSON shape
// ---------------------------------------------------------------------------

#[test]
fn list_json_shape_has_nulls_not_absent_keys() {
    let missing_dir = tempdir().unwrap();
    fs::create_dir_all(missing_dir.path().join("__threads__")).unwrap();
    let missing_path = missing_dir.path().to_path_buf();

    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();
    register(config_dir.path(), cwd.path(), "ghost", &missing_path);
    fs::remove_dir_all(&missing_path).unwrap();

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let rows: Value = serde_json::from_str(&stdout).unwrap();
    let arr = rows.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    let row = &arr[0];
    assert_eq!(row["name"], "ghost");
    assert_eq!(row["health"], "missing");
    for key in [
        "state",
        "open",
        "needs_you",
        "open_questions",
        "idle_days",
        "by_state",
        "current",
        "path",
    ] {
        assert!(
            row.get(key).is_some(),
            "key `{key}` must be present (not absent) even for an unhealthy row: {row}"
        );
    }
    for key in ["state", "open", "needs_you", "open_questions", "idle_days", "by_state"] {
        assert!(
            row[key].is_null(),
            "numeric/by_state key `{key}` must be JSON null for a non-ok row, not a value: {row}"
        );
    }
}

#[test]
fn list_json_array_sorted_by_name() {
    let Some((_dir_a, root_a)) = arrange_topic("sort-a") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let Some((_dir_b, root_b)) = arrange_topic("sort-b") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();
    register(config_dir.path(), cwd.path(), "zebra", &root_b);
    register(config_dir.path(), cwd.path(), "alpha", &root_a);

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let rows: Value = serde_json::from_str(&stdout).unwrap();
    let names: Vec<&str> = rows.as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["alpha", "zebra"], "rows must be sorted by name: {names:?}");
}

// ---------------------------------------------------------------------------
// 7. Human table headers are exactly the DRY set (no `open-Qs`)
// ---------------------------------------------------------------------------

#[test]
fn list_table_headers_are_dry() {
    let Some((_dir, root)) = arrange_topic("headers-topic") else {
        eprintln!("skipping: git CLI not on PATH");
        return;
    };
    let config_dir = tempdir().unwrap();
    let cwd = tempdir().unwrap();
    register(config_dir.path(), cwd.path(), "eta", &root);

    let (code, stdout, stderr) = run_umbod(config_dir.path(), cwd.path(), &["list"]);
    assert_eq!(code, 0, "{stderr}");
    for header in ["project", "health", "open", "needs-you", "idle(days)", "path"] {
        assert!(stdout.contains(header), "missing expected header `{header}`: {stdout}");
    }
    assert!(!stdout.contains("open-Qs"), "list must NOT carry a DRY-violating open-Qs column: {stdout}");
}
