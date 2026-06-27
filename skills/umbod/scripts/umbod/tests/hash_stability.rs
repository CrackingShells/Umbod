//! Integration tests for `state::pi_files_hash`.
//!
//! Validates the three properties the auto-flip predicate depends on:
//! 1. **Determinism**: identical content yields identical hash.
//! 2. **Sensitivity**: any byte change in any of the four PI files
//!    yields a different hash.
//! 3. **mtime-independence**: touching the mtime without changing
//!    bytes does NOT change the hash. Load-bearing on iCloud /
//!    Dropbox / VirtioFS shares where sync events rewrite mtimes.
//!
//! mtime manipulation uses the `filetime` dev-dependency.

use filetime::{set_file_mtime, FileTime};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};
use tempfile::tempdir;
use umbod::state::pi_files_hash;

fn write_pi_files(root: &Path, intent: &str, inbox: &str, questions: &str, status: &str) {
    fs::write(root.join("INTENT.md"), intent).unwrap();
    fs::write(root.join("INBOX.md"), inbox).unwrap();
    fs::write(root.join("QUESTIONS.md"), questions).unwrap();
    fs::write(root.join("STATUS.md"), status).unwrap();
}

#[test]
fn hash_stability_identical_content_same_hash() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    write_pi_files(a.path(), "intent", "inbox", "q", "s");
    write_pi_files(b.path(), "intent", "inbox", "q", "s");
    let ha = pi_files_hash(a.path()).unwrap();
    let hb = pi_files_hash(b.path()).unwrap();
    assert_eq!(ha, hb);
}

#[test]
fn hash_stability_changes_when_intent_changes() {
    let dir = tempdir().unwrap();
    write_pi_files(dir.path(), "intent v1", "i", "q", "s");
    let h1 = pi_files_hash(dir.path()).unwrap();
    write_pi_files(dir.path(), "intent v2", "i", "q", "s");
    let h2 = pi_files_hash(dir.path()).unwrap();
    assert_ne!(h1, h2);
}

#[test]
fn hash_stability_changes_when_inbox_changes() {
    let dir = tempdir().unwrap();
    write_pi_files(dir.path(), "i", "inbox v1", "q", "s");
    let h1 = pi_files_hash(dir.path()).unwrap();
    write_pi_files(dir.path(), "i", "inbox v2", "q", "s");
    let h2 = pi_files_hash(dir.path()).unwrap();
    assert_ne!(h1, h2);
}

#[test]
fn hash_stability_changes_when_questions_changes() {
    let dir = tempdir().unwrap();
    write_pi_files(dir.path(), "i", "ix", "questions v1", "s");
    let h1 = pi_files_hash(dir.path()).unwrap();
    write_pi_files(dir.path(), "i", "ix", "questions v2", "s");
    let h2 = pi_files_hash(dir.path()).unwrap();
    assert_ne!(h1, h2);
}

#[test]
fn hash_stability_changes_when_status_changes() {
    let dir = tempdir().unwrap();
    write_pi_files(dir.path(), "i", "ix", "q", "status v1");
    let h1 = pi_files_hash(dir.path()).unwrap();
    write_pi_files(dir.path(), "i", "ix", "q", "status v2");
    let h2 = pi_files_hash(dir.path()).unwrap();
    assert_ne!(h1, h2);
}

#[test]
fn hash_stability_unchanged_when_only_mtime_changes() {
    let dir = tempdir().unwrap();
    write_pi_files(dir.path(), "intent", "inbox", "q", "s");
    let h_before = pi_files_hash(dir.path()).unwrap();

    // Bump every file's mtime by an hour without touching content.
    let bumped = FileTime::from_system_time(SystemTime::now() + Duration::from_secs(3600));
    for name in ["INTENT.md", "INBOX.md", "QUESTIONS.md", "STATUS.md"] {
        set_file_mtime(dir.path().join(name), bumped).unwrap();
    }
    let h_after = pi_files_hash(dir.path()).unwrap();
    assert_eq!(
        h_before, h_after,
        "hash must be mtime-independent (sync-safe predicate)"
    );
}

#[test]
fn hash_stability_missing_files_treated_as_empty() {
    // A topic with no INBOX/QUESTIONS/STATUS yet (only INTENT) must still
    // hash deterministically — equivalent to creating empty placeholders.
    let dir1 = tempdir().unwrap();
    fs::write(dir1.path().join("INTENT.md"), "brief").unwrap();
    let h1 = pi_files_hash(dir1.path()).unwrap();

    let dir2 = tempdir().unwrap();
    fs::write(dir2.path().join("INTENT.md"), "brief").unwrap();
    fs::write(dir2.path().join("INBOX.md"), "").unwrap();
    fs::write(dir2.path().join("QUESTIONS.md"), "").unwrap();
    fs::write(dir2.path().join("STATUS.md"), "").unwrap();
    let h2 = pi_files_hash(dir2.path()).unwrap();

    assert_eq!(h1, h2, "missing files must hash like empty files");
}

#[test]
fn hash_stability_resists_boundary_injection() {
    // Concatenating "INTENT-content" + "INBOX-content" naively (without
    // framing) would let an attacker move bytes from INBOX into INTENT
    // and hit the same hash. The `<filename>:<bytes>\0` framing must
    // make these two arrangements distinguishable.
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    write_pi_files(a.path(), "ABCDEF", "GHIJKL", "", "");
    write_pi_files(b.path(), "ABC", "DEFGHIJKL", "", "");
    let ha = pi_files_hash(a.path()).unwrap();
    let hb = pi_files_hash(b.path()).unwrap();
    assert_ne!(
        ha, hb,
        "framing must distinguish boundary-shifted concatenations"
    );
}
