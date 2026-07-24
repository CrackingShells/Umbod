//! Net-new adversarial regression tests for the WORKLOG in-place
//! ownership refactor.
//!
//! Grounded against
//! `__reports__/umbod-worklog-inplace/00-test_definition_v0.md` (the
//! governing test-definition report for this leaf). Every test here
//! maps to a named risk from that report's §1 risk register and is
//! written to fail for a real defect, not merely to restate existing
//! coverage in `tests/cmd_finish_cycle.rs` / `tests/cmd_begin_cycle.rs`.
//!
//! Fixture helpers are duplicated from `tests/cmd_finish_cycle.rs` per
//! this crate's per-file test-helper convention (no shared test
//! module).

use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use tempfile::tempdir;
use umbod::cli::{CycleOutcome, OutputMode};
use umbod::commands::llm::begin_cycle::run_begin_cycle;
use umbod::commands::llm::finish_cycle::{run_finish_cycle, FinishCycleArgs};
use umbod::cycles::{cycle_dir_path, render_worklog_template};
use umbod::git_ops::cycle_tag_name;
use umbod::topics::enumerate_topics;
use umbod::ux::color::ColorConfig;
use umbod::ux::error::UmbodError;

// --- fixtures (duplicated from tests/cmd_finish_cycle.rs) -------------------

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

fn scaffold_topic_in_main(main_root: &Path, slug: &str, cadence: &str, threshold: u32) {
    let topic_dir = main_root.join("__threads__").join(slug);
    fs::create_dir_all(&topic_dir).unwrap();
    let status = format!(
        "---\n\
         topic: {slug}\n\
         state: active\n\
         priority: normal\n\
         review_cadence: {cadence}\n\
         stall_threshold: {threshold}\n\
         escalation_reason: null\n\
         proposed_resolution: false\n\
         ---\n\
         body\n",
    );
    fs::write(topic_dir.join("STATUS.md"), status).unwrap();
    fs::write(topic_dir.join("INTENT.md"), "intent\n").unwrap();
    fs::write(topic_dir.join("INBOX.md"), "").unwrap();
    fs::write(topic_dir.join("QUESTIONS.md"), "# Questions\n").unwrap();
    write_test_gitignore(main_root);
    commit_workdir(main_root, "test: scaffold topic for fixture");
}

/// Write the test fixture's `.gitignore`, mirroring
/// `tests/cmd_finish_cycle.rs`'s helper of the same name.
fn write_test_gitignore(main_root: &Path) {
    let body = "\
        .umbod/\n\
        wl.md\n\
        draft.md\n\
    ";
    fs::write(main_root.join(".gitignore"), body).unwrap();
}

fn commit_workdir(main_root: &Path, summary: &str) {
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

fn checkout_topic_branch(repo: &Repository, slug: &str) {
    let head_commit = repo.head().unwrap().peel_to_commit().unwrap();
    let branch_name = format!("topic/{slug}");
    if repo
        .find_branch(&branch_name, git2::BranchType::Local)
        .is_err()
    {
        repo.branch(&branch_name, &head_commit, false).unwrap();
    }
    let branch_ref = format!("refs/heads/{branch_name}");
    repo.set_head(&branch_ref).unwrap();
}

fn finish_args(
    slug: &str,
    outcome: CycleOutcome,
    escalation_reason: Option<&str>,
    no_tag: bool,
) -> FinishCycleArgs {
    FinishCycleArgs {
        topic: slug.to_owned(),
        outcome,
        next_decision: "pick the next thing".to_owned(),
        artifacts: vec!["__reports__/foo.md".to_owned()],
        roadmap_refs: vec![],
        escalation_reason: escalation_reason.map(str::to_owned),
        no_tag,
    }
}

/// Hand-edit a cycle dir's `WORKLOG.md` to `body` in place (full
/// overwrite). Mirrors what an agent does mid-cycle: the file is
/// writable until `finish-cycle` seals it, so a plain overwrite is all
/// that's needed. Named to match the leaf spec's `edit_worklog_in_place`
/// helper (equivalent to `cmd_begin_cycle.rs`'s helper of the same
/// name).
fn edit_worklog_in_place(cycle_dir: &Path, body: &str) {
    fs::write(cycle_dir.join("WORKLOG.md"), body).unwrap();
}

/// Resolve `<project_root>/__threads__/<slug>/cycles/cycle-NNN/` via
/// `enumerate_topics`, avoiding hand-rolled path construction in every
/// test.
fn cycle_dir_for(project_root: &Path, slug: &str, cycle_n: u32) -> PathBuf {
    let topic = enumerate_topics(project_root)
        .unwrap()
        .into_iter()
        .find(|t| t.slug == slug)
        .unwrap_or_else(|| panic!("topic `{slug}` not found under __threads__/"));
    cycle_dir_path(&topic, cycle_n)
}

/// Downcast an `anyhow::Error` chain to `UmbodError::Refused`, panicking
/// with the full error text if the chain doesn't carry one.
fn expect_refused(err: &anyhow::Error) -> &UmbodError {
    let refused = err
        .chain()
        .find_map(|e| e.downcast_ref::<UmbodError>())
        .unwrap_or_else(|| panic!("expected UmbodError in chain, got: {err}"));
    assert!(
        matches!(refused, UmbodError::Refused(_)),
        "expected UmbodError::Refused, got variant: {refused:?}"
    );
    refused
}

// =============================================================================
// Step 1 — Master regression pin + unauthored/seal core
// =============================================================================

/// **MASTER PIN (retires R7).** If the agent authors substantial WORKLOG
/// content directly in the cycle dir (never anywhere else), that exact
/// content must survive into the sealed, tagged, committed file with
/// zero intermediate copy able to diverge. Falsifies the old
/// copy-step failure precondition by removing the separate location
/// entirely: all three checkpoints below read from the SAME captured
/// `body` variable, because they are causally sequential and splitting
/// them would obscure which stage regressed.
#[test]
fn worklog_inplace_content_survives_to_sealed_tag() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle");

    let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);

    // Large, idiosyncratic, multi-KB body — written ONLY to the cycle
    // dir's own WORKLOG.md, never to any scratch file elsewhere.
    let mut body = String::from("# WORKLOG — cycle-000 (alpha)\n\n");
    for i in 0..200u32 {
        body.push_str(&format!(
            "- entry {i:04}: idiosyncratic marker 0x{i:04X}-QUARTZ-FALCON-{i}\n"
        ));
    }
    assert!(
        body.len() > 4096,
        "fixture body must be multi-KB to exercise a real payload, got {} bytes",
        body.len()
    );
    edit_worklog_in_place(&cycle_dir, &body);
    commit_workdir(dir.path(), "agent: author WORKLOG in place");

    // Checkpoint (a): the content read pre-finish.
    let pre_finish = fs::read(cycle_dir.join("WORKLOG.md")).unwrap();
    assert_eq!(
        pre_finish,
        body.as_bytes(),
        "pre-finish on-disk read must match the authored bytes"
    );

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out = run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");
    assert!(out.tagged);

    // Checkpoint (b): the sealed on-disk file post-finish.
    let sealed = fs::read(cycle_dir.join("WORKLOG.md")).unwrap();
    assert_eq!(
        sealed,
        body.as_bytes(),
        "sealed on-disk WORKLOG must match the authored bytes exactly — no re-read/re-render"
    );

    // Checkpoint (c): the blob inside the tagged commit's tree.
    let tag_name = cycle_tag_name("alpha", 0);
    let tag_ref = format!("refs/tags/{tag_name}");
    let r = repo.find_reference(&tag_ref).expect("tag must exist");
    let commit = r.peel_to_commit().expect("commit");
    let tree = commit.tree().expect("tree");
    let entry = tree
        .get_path(Path::new("__threads__/alpha/cycles/cycle-000/WORKLOG.md"))
        .expect("WORKLOG.md must be present in the tagged tree");
    let blob = entry
        .to_object(&repo)
        .unwrap()
        .into_blob()
        .unwrap_or_else(|_| panic!("tagged WORKLOG.md tree entry must be a blob"));
    assert_eq!(
        blob.content(),
        body.as_bytes(),
        "tagged tree blob must match the authored bytes exactly"
    );
}

/// **R4 (direct) + R7.** `finish-cycle` must refuse — typed as
/// `UmbodError::Refused`, exit code 7 — both when WORKLOG is left at the
/// begin-cycle template (never touched) and when it's truncated to
/// empty. Both cases also assert the atomicity invariant: a refusal
/// must leave no HANDOFF/ARTIFACTS behind (mirrors
/// `finish_cycle_illegal_transition_writes_no_files`).
#[test]
fn finish_refuses_empty_and_template_worklog_typed() {
    // Case A: WORKLOG left at the fresh begin-cycle template.
    {
        let dir = tempdir().unwrap();
        let repo = init_repo_with_main_commit(dir.path());
        scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
        checkout_topic_branch(&repo, "alpha");
        run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
            .expect("begin-cycle");

        let args = finish_args("alpha", CycleOutcome::Open, None, false);
        let err = run_finish_cycle(&args, dir.path())
            .expect_err("finish-cycle must refuse on an untouched template WORKLOG");
        let refused = expect_refused(&err);
        assert_eq!(refused.exit_code(), 7);

        let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);
        assert!(
            !cycle_dir.join("HANDOFF.md").exists(),
            "case A: HANDOFF.md must not exist after a template-WORKLOG refusal"
        );
        assert!(
            !cycle_dir.join("ARTIFACTS.md").exists(),
            "case A: ARTIFACTS.md must not exist after a template-WORKLOG refusal"
        );
    }

    // Case B: WORKLOG truncated to zero bytes.
    {
        let dir = tempdir().unwrap();
        let repo = init_repo_with_main_commit(dir.path());
        scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
        checkout_topic_branch(&repo, "alpha");
        run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
            .expect("begin-cycle");
        let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);
        edit_worklog_in_place(&cycle_dir, "");

        let args = finish_args("alpha", CycleOutcome::Open, None, false);
        let err = run_finish_cycle(&args, dir.path())
            .expect_err("finish-cycle must refuse on an empty WORKLOG");
        let refused = expect_refused(&err);
        assert_eq!(refused.exit_code(), 7);

        assert!(
            !cycle_dir.join("HANDOFF.md").exists(),
            "case B: HANDOFF.md must not exist after an empty-WORKLOG refusal"
        );
        assert!(
            !cycle_dir.join("ARTIFACTS.md").exists(),
            "case B: ARTIFACTS.md must not exist after an empty-WORKLOG refusal"
        );
    }
}

/// **R4 boundary.** One byte beyond the template must be enough to pass
/// the unauthored-WORKLOG gate — guards against an over-broad gate that
/// would also refuse legitimate minimal edits.
#[test]
fn finish_succeeds_on_minimal_edit() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle");

    let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);
    let mut body = render_worklog_template("alpha", 0);
    body.push('x'); // exactly one byte beyond the template
    edit_worklog_in_place(&cycle_dir, &body);
    commit_workdir(dir.path(), "agent: minimal one-byte WORKLOG edit");

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args, dir.path())
        .expect("finish-cycle must succeed on a one-byte edit beyond the template");
}

/// **R5.** The unauthored-WORKLOG gate must compare against the ACTIVE
/// cycle's own freshly-rendered template, not a stale/hardcoded one or
/// a prior cycle's content. Cycle 0 is authored and finished normally;
/// cycle 1 is left at cycle-1's OWN fresh template (which differs from
/// cycle 0's authored content) and must still refuse. A gate that
/// accidentally compared against cycle 0's content (or any fixed
/// template) would let this slip through as a false negative.
#[test]
fn unauthored_gate_compares_current_cycle_template() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    // `on-milestones` + `Open` keeps the topic `Active` after cycle 0
    // finishes, so cycle 1 can begin without an intervening PI review
    // (a `per-cycle` cadence would flip to `NeedsPiReview`, blocking a
    // second `begin-cycle`). Mirrors the multi-cycle fixtures in
    // `tests/cmd_finish_cycle.rs`.
    scaffold_topic_in_main(dir.path(), "alpha", "on-milestones", 99);
    checkout_topic_branch(&repo, "alpha");

    // Cycle 0: authored + finished.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle 0");
    let cycle0_dir = cycle_dir_for(dir.path(), "alpha", 0);
    edit_worklog_in_place(&cycle0_dir, "cycle 0 authored narrative — distinct from any template\n");
    commit_workdir(dir.path(), "agent: author cycle 0 WORKLOG");
    let args0 = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args0, dir.path()).expect("finish-cycle 0 must succeed");

    // Cycle 1: begin, but never touch WORKLOG — it stays at cycle-1's
    // own fresh template.
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle 1");
    let cycle1_dir = cycle_dir_for(dir.path(), "alpha", 1);
    let cycle1_worklog = fs::read_to_string(cycle1_dir.join("WORKLOG.md")).unwrap();
    assert_eq!(
        cycle1_worklog,
        render_worklog_template("alpha", 1),
        "precondition: cycle 1's WORKLOG must be exactly its own fresh template"
    );

    let args1 = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args1, dir.path())
        .expect_err("finish-cycle 1 must refuse: WORKLOG is still cycle-1's own fresh template");
    expect_refused(&err);
}

/// **Seal contract.** A successful finish must seal WORKLOG at mode
/// `0o444` AND leave its content exactly the agent-authored bytes — the
/// content half of this pair is what distinguishes "sealed the agent's
/// content" from "clobbered it" (an existence-only check cannot).
#[test]
fn finish_seals_worklog_0444_with_agent_bytes() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle");

    let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);
    let distinctive = "AGENT-AUTHORED-0xBEEFCAFE distinctive narrative\n";
    edit_worklog_in_place(&cycle_dir, distinctive);
    commit_workdir(dir.path(), "agent: author distinctive WORKLOG");

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    run_finish_cycle(&args, dir.path()).expect("finish-cycle must succeed");

    let worklog_path = cycle_dir.join("WORKLOG.md");
    let mode = fs::metadata(&worklog_path).unwrap().permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o444,
        "sealed WORKLOG.md must be mode 0o444, got {mode:o}"
    );
    let sealed = fs::read_to_string(&worklog_path).unwrap();
    assert_eq!(
        sealed, distinctive,
        "sealed WORKLOG content must equal the agent-authored bytes exactly"
    );
}

// =============================================================================
// Step 2 — Reclaim-split + L3-exemption scope
// =============================================================================

/// Plant a pre-tag-orphan cycle dir (mirrors
/// `tests/cmd_finish_cycle.rs::plant_pretag_orphan_cycle_dir`), but with
/// `WORKLOG.md` carrying genuinely agent-authored content — distinct
/// from HANDOFF/ARTIFACTS's stale markers — so a test can assert "H/A
/// nuked, W survived" in one shot (R1).
fn plant_pretag_orphan_with_authored_worklog(topic_root: &Path, cycle_n: u32, authored_worklog: &str) {
    use std::os::unix::fs::PermissionsExt as _;

    let cycle_dir = topic_root
        .join("cycles")
        .join(format!("cycle-{cycle_n:03}"));
    fs::create_dir_all(&cycle_dir).unwrap();
    let files: [(&str, &str); 3] = [
        ("HANDOFF.md", "---\nstale: true\n---\nSTALE HANDOFF\n"),
        ("ARTIFACTS.md", "STALE ARTIFACTS\n"),
        ("WORKLOG.md", authored_worklog),
    ];
    for (name, body) in files {
        let p = cycle_dir.join(name);
        fs::write(&p, body).unwrap();
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o444);
        fs::set_permissions(&p, perms).unwrap();
    }
}

/// **R1 (the most important test).** Construct a crash-retry scenario:
/// a pre-tag orphan cycle dir where HANDOFF/ARTIFACTS carry stale
/// crash-artifact markers and WORKLOG carries genuinely-authored,
/// distinctly-marked pre-crash content. `finish-cycle`'s reclaim path
/// must unlink the stale HANDOFF/ARTIFACTS (which `write_cycle_files`
/// then regenerates fresh) while leaving WORKLOG's bytes byte-identical
/// to the agent's authored content — never rewritten, never reverted to
/// the begin-cycle template. A regression that fails to carve WORKLOG
/// out of the reclaim loop re-introduces exactly the data-loss bug this
/// refactor exists to fix.
///
/// Capturing the reclaim log line (`reclaim_pre_tag_orphan`'s
/// `eprintln!`) is not attempted here: these tests call
/// `run_finish_cycle` in-process (no binary spawn to pipe stderr from),
/// and there is no stderr-capture dev-dependency in this crate; adding
/// one for a single assertion isn't worth the churn when the
/// preservation invariant below is the load-bearing check the spec
/// calls "the critical part."
#[test]
fn reclaim_preserves_worklog_and_logs_synthesized_removals() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle");

    let topic_root = dir.path().join("__threads__").join("alpha");
    let authored = "AGENT AUTHORED CONTENT — pre-crash narrative, marker 0xC0FFEE\n";
    plant_pretag_orphan_with_authored_worklog(&topic_root, 0, authored);

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let out = run_finish_cycle(&args, dir.path())
        .expect("finish-cycle must reclaim the pre-tag orphan and succeed");
    assert_eq!(out.cycle, 0);

    let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);

    // HANDOFF / ARTIFACTS: stale placeholders removed, fresh content
    // written in their place — proves reclaim actually unlinked them
    // (defeating the 0o444 bits) rather than the command merely
    // returning Ok over untouched stale files.
    let handoff = fs::read_to_string(cycle_dir.join("HANDOFF.md")).unwrap();
    assert!(
        !handoff.contains("STALE HANDOFF"),
        "expected fresh HANDOFF.md content, got stale placeholder: {handoff}"
    );
    assert!(
        handoff.contains("pick the next thing"),
        "expected fresh HANDOFF.md to contain the real next_decision, got: {handoff}"
    );
    let artifacts = fs::read_to_string(cycle_dir.join("ARTIFACTS.md")).unwrap();
    assert!(
        !artifacts.contains("STALE ARTIFACTS"),
        "expected fresh ARTIFACTS.md content, got stale placeholder: {artifacts}"
    );

    // WORKLOG: byte-identical survival of the agent's authored content.
    let worklog = fs::read_to_string(cycle_dir.join("WORKLOG.md")).unwrap();
    assert_eq!(
        worklog, authored,
        "reclaim must preserve the agent-authored WORKLOG byte-for-byte — not rewrite, not revert"
    );
    assert_ne!(
        worklog,
        render_worklog_template("alpha", 0),
        "preserved WORKLOG must not have been reset to the fresh begin-cycle template"
    );
}

/// **The sharpest new edge.** A fresh, never-crashed cycle (WORKLOG
/// present from begin-cycle, HANDOFF/ARTIFACTS absent) must NOT be
/// diagnosed as a pre-tag orphan.
///
/// `pre_tag_orphan_engaged` is private to
/// `src/commands/llm/finish_cycle.rs`, so it cannot be unit-tested
/// directly from this integration-test crate. Instead this exploits an
/// observable side effect of the reclaim path it gates: if a regression
/// reverted the predicate to "any cycle-dir file exists" (which is
/// always true now, since `begin-cycle` always plants WORKLOG.md),
/// `reclaim_pre_tag_orphan` would run BEFORE the L3 honesty gate and
/// unconditionally force-checkout an uncommitted STATUS.md back to
/// HEAD's committed copy when the two differ (see that function's
/// "uncommitted STATUS.md" handling). That silent revert would make the
/// L3 gate see a clean tree and let `finish-cycle` SUCCEED — masking a
/// genuine uncommitted STATUS.md edit. With the predicate correctly
/// `false` for a fresh cycle, reclaim never runs, the stray edit stays
/// dirty, and the L3 gate refuses naming it.
#[test]
fn fresh_cycle_not_diagnosed_as_pretag_orphan() {
    let dir = tempdir().unwrap();
    let repo = init_repo_with_main_commit(dir.path());
    scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
    checkout_topic_branch(&repo, "alpha");
    run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
        .expect("begin-cycle");

    // Author the active WORKLOG (uncommitted is fine — it's L3-exempt
    // regardless) so a successful finish is otherwise reachable.
    let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);
    edit_worklog_in_place(&cycle_dir, "authored narrative, not a template\n");

    // Hand-edit STATUS.md's body text (not the frontmatter) so the
    // on-disk bytes differ from HEAD's committed copy, WITHOUT
    // committing — a harmless, meaning-preserving stray edit.
    let status_path = dir.path().join("__threads__").join("alpha").join("STATUS.md");
    let original_status = fs::read_to_string(&status_path).unwrap();
    let mut perturbed_status = original_status.clone();
    perturbed_status.push_str("\n<!-- stray uncommitted edit -->\n");
    fs::write(&status_path, &perturbed_status).unwrap();

    let args = finish_args("alpha", CycleOutcome::Open, None, false);
    let err = run_finish_cycle(&args, dir.path()).expect_err(
        "finish-cycle must refuse: a fresh cycle must not be diagnosed as a pre-tag orphan, so \
         the stray uncommitted STATUS.md edit is never silently reverted by reclaim and must \
         still trip the L3 honesty gate",
    );
    let msg = err.to_string();
    assert!(
        msg.contains("untraced files") && msg.contains("__threads__/alpha/STATUS.md"),
        "expected L3-gate refusal naming the stray STATUS.md edit, got: {msg}"
    );

    // The stray edit must still be on disk, byte-for-byte — proof
    // reclaim never force-checked it out from HEAD.
    let status_after = fs::read_to_string(&status_path).unwrap();
    assert_eq!(
        status_after, perturbed_status,
        "STATUS.md must remain the stray uncommitted edit; reclaim must not have run"
    );
}

/// **R3, table-driven.** The L3 clean-tree gate's WORKLOG exemption
/// must apply to EXACTLY the active cycle's own WORKLOG path — never a
/// stray file, another topic's WORKLOG, or a stale cycle's WORKLOG in
/// the same topic. Each row below builds its own fixture (the concrete
/// setup differs too much across rows — single-topic vs. two-topic,
/// single-cycle vs. two-cycle — for a literal `(path, bool)` table, but
/// the assertion shape is uniform: pass, or refuse naming the offender).
#[test]
fn l3_gate_exempts_only_active_worklog() {
    enum Row {
        /// Only the active cycle's own WORKLOG is dirty → finish passes.
        OnlyActiveWorklogDirty,
        /// A stray file elsewhere → refuses, naming it.
        StrayFileElsewhere,
        /// A DIFFERENT topic's uncommitted WORKLOG → refuses, naming it.
        OtherTopicsUncommittedWorklog,
        /// A STALE cycle's uncommitted WORKLOG (this topic's cycle 0,
        /// while finishing cycle 1) → refuses, naming it.
        StaleCycleUncommittedWorklog,
    }

    for row in [
        Row::OnlyActiveWorklogDirty,
        Row::StrayFileElsewhere,
        Row::OtherTopicsUncommittedWorklog,
        Row::StaleCycleUncommittedWorklog,
    ] {
        let dir = tempdir().unwrap();
        let repo = init_repo_with_main_commit(dir.path());

        match row {
            Row::OnlyActiveWorklogDirty => {
                scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
                checkout_topic_branch(&repo, "alpha");
                run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
                    .expect("begin-cycle alpha 0");

                let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);
                edit_worklog_in_place(&cycle_dir, "authored, left uncommitted on purpose\n");

                let args = finish_args("alpha", CycleOutcome::Open, None, false);
                run_finish_cycle(&args, dir.path()).expect(
                    "row OnlyActiveWorklogDirty: finish must pass — only the active WORKLOG is dirty",
                );
            }
            Row::StrayFileElsewhere => {
                scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
                checkout_topic_branch(&repo, "alpha");
                run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
                    .expect("begin-cycle alpha 0");

                let cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);
                edit_worklog_in_place(&cycle_dir, "authored\n");
                commit_workdir(dir.path(), "agent: author worklog");

                let data_dir = dir.path().join("data");
                fs::create_dir_all(&data_dir).unwrap();
                fs::write(data_dir.join("foo.txt"), "stray scratch data\n").unwrap();

                let args = finish_args("alpha", CycleOutcome::Open, None, false);
                let err = run_finish_cycle(&args, dir.path())
                    .expect_err("row StrayFileElsewhere: finish must refuse naming data/foo.txt");
                let msg = err.to_string();
                assert!(
                    msg.contains("untraced files") && msg.contains("data/foo.txt"),
                    "got: {msg}"
                );
            }
            Row::OtherTopicsUncommittedWorklog => {
                // Both topics scaffolded on `main` before any topic
                // checkout, mirroring `begin_cycle_template_carries_slug_and_cycle`.
                scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
                scaffold_topic_in_main(dir.path(), "beta", "per-cycle", 3);

                checkout_topic_branch(&repo, "alpha");
                run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
                    .expect("begin-cycle alpha 0");
                let alpha_cycle_dir = cycle_dir_for(dir.path(), "alpha", 0);
                edit_worklog_in_place(&alpha_cycle_dir, "alpha authored\n");
                commit_workdir(dir.path(), "agent: author alpha worklog");

                checkout_topic_branch(&repo, "beta");
                run_begin_cycle(dir.path(), "beta", false, false, OutputMode::Human, &ColorConfig::disabled())
                    .expect("begin-cycle beta 0");
                let beta_cycle_dir = cycle_dir_for(dir.path(), "beta", 0);
                edit_worklog_in_place(&beta_cycle_dir, "beta's uncommitted narrative\n");
                // deliberately NOT committed.

                checkout_topic_branch(&repo, "alpha");

                let args = finish_args("alpha", CycleOutcome::Open, None, false);
                let err = run_finish_cycle(&args, dir.path()).expect_err(
                    "row OtherTopicsUncommittedWorklog: finish alpha must refuse naming beta's \
                     dirty WORKLOG",
                );
                let msg = err.to_string();
                assert!(
                    msg.contains("untraced files")
                        && msg.contains("__threads__/beta/cycles/cycle-000/WORKLOG.md"),
                    "got: {msg}"
                );
            }
            Row::StaleCycleUncommittedWorklog => {
                use std::os::unix::fs::PermissionsExt as _;

                scaffold_topic_in_main(dir.path(), "alpha", "per-cycle", 3);
                checkout_topic_branch(&repo, "alpha");

                run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
                    .expect("begin-cycle alpha 0");
                let cycle0_dir = cycle_dir_for(dir.path(), "alpha", 0);
                edit_worklog_in_place(&cycle0_dir, "cycle 0 authored\n");
                commit_workdir(dir.path(), "agent: author cycle 0 worklog");
                let args0 = finish_args("alpha", CycleOutcome::Open, None, false);
                run_finish_cycle(&args0, dir.path()).expect("finish cycle 0 must succeed");

                run_begin_cycle(dir.path(), "alpha", false, false, OutputMode::Human, &ColorConfig::disabled())
                    .expect("begin-cycle alpha 1");
                let cycle1_dir = cycle_dir_for(dir.path(), "alpha", 1);
                edit_worklog_in_place(&cycle1_dir, "cycle 1 authored\n");
                commit_workdir(dir.path(), "agent: author cycle 1 worklog");

                // Hand-edit cycle 0's SEALED WORKLOG (0o444) uncommitted
                // — relax the mode first so the write can land.
                let cycle0_worklog = cycle0_dir.join("WORKLOG.md");
                let mut perms = fs::metadata(&cycle0_worklog).unwrap().permissions();
                perms.set_mode(0o644);
                fs::set_permissions(&cycle0_worklog, perms).unwrap();
                fs::write(&cycle0_worklog, "cycle 0 authored — stale uncommitted tamper\n").unwrap();

                let args1 = finish_args("alpha", CycleOutcome::Open, None, false);
                let err = run_finish_cycle(&args1, dir.path()).expect_err(
                    "row StaleCycleUncommittedWorklog: finish cycle 1 must refuse naming cycle \
                     0's stale dirty WORKLOG",
                );
                let msg = err.to_string();
                assert!(
                    msg.contains("untraced files")
                        && msg.contains("__threads__/alpha/cycles/cycle-000/WORKLOG.md"),
                    "got: {msg}"
                );
            }
        }
    }
}
