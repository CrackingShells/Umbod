//! Build script for `umbod`.
//!
//! Embeds git provenance (SHA, dirty-flag, source directory, build
//! timestamp, crate version) into the binary at compile time via
//! `cargo:rustc-env` instructions.  Six variables are emitted:
//!
//! | Variable | Contents |
//! | --- | --- |
//! | `BUILD_GIT_SHA` | 7-char short HEAD SHA (`unknown` when git absent) |
//! | `BUILD_GIT_DIRTY` | `true` / `false` / `unknown` |
//! | `BUILD_SOURCE_DIR` | `CARGO_MANIFEST_DIR` at compile time |
//! | `BUILD_TIMESTAMP` | ISO-8601 UTC timestamp of the build |
//! | `CRATE_VERSION` | `Cargo.toml` version string |
//! | `BUILD_INSTALL_SOURCE` | `registry` / `local` / `unknown` (see [`install_source`]) |
//!
//! The script is intentionally infallible: if a git command fails (no
//! repo, no git binary, detached HEAD, CI sandbox) the sentinel value
//! `unknown` is used so the build still succeeds.

use std::path::Path;
use std::process::Command;

use vergen_gitcl::{BuildBuilder, Emitter, GitclBuilder};

fn main() {
    emit_vergen_instructions();
    emit_provenance_vars();
}

/// Run the vergen emitter for `VERGEN_BUILD_*` and `VERGEN_GIT_*`
/// instructions.  Failures are silently swallowed — the binary must
/// always build even when git is absent (e.g. vendored source tarballs).
fn emit_vergen_instructions() {
    let build = BuildBuilder::default()
        .build_timestamp(true)
        .build()
        .ok();
    let gitcl = GitclBuilder::default()
        .sha(true)
        .dirty(false)
        .build()
        .ok();

    let mut emitter = Emitter::default();
    if let Some(b) = &build {
        let _ = emitter.add_instructions(b);
    }
    if let Some(g) = &gitcl {
        let _ = emitter.add_instructions(g);
    }
    let _ = emitter.emit();
}

/// Emit the exact `BUILD_*` / `CRATE_VERSION` env vars consumed by
/// `cli.rs` for the `--version` string.  Each git invocation has a
/// fallback sentinel so the build is robust when git is absent.
fn emit_provenance_vars() {
    let sha = git_short_sha().unwrap_or_else(|| "unknown".to_owned());
    let dirty = git_dirty().unwrap_or_else(|| "unknown".to_owned());
    // CARGO_MANIFEST_DIR is always set by cargo; unwrap is safe here.
    let source_dir = std::env::var("CARGO_MANIFEST_DIR")
        .unwrap_or_else(|_| "unknown".to_owned());
    let timestamp = build_timestamp();
    let install_source = install_source();
    // CARGO_PKG_VERSION is always set by cargo; unwrap is safe here.
    let version = std::env::var("CARGO_PKG_VERSION")
        .unwrap_or_else(|_| "0.0.0".to_owned());

    // Assemble the full version string consumed by `--version`.
    // Shape: `0.1.0 (sha date)` or `0.1.0 (sha date, dirty)`.
    // The SHA is followed by a space (not a comma) so that the
    // consistency-check regex `[0-9a-f]{7,} ` matches cleanly.
    let dirty_tag = if dirty == "true" { ", dirty" } else { "" };
    let umbod_version =
        format!("{version} ({sha} {timestamp}{dirty_tag})");

    println!("cargo:rustc-env=BUILD_GIT_SHA={sha}");
    println!("cargo:rustc-env=BUILD_GIT_DIRTY={dirty}");
    println!("cargo:rustc-env=BUILD_SOURCE_DIR={source_dir}");
    println!("cargo:rustc-env=BUILD_TIMESTAMP={timestamp}");
    println!("cargo:rustc-env=CRATE_VERSION={version}");
    println!("cargo:rustc-env=BUILD_INSTALL_SOURCE={install_source}");
    println!("cargo:rustc-env=UMBOD_VERSION={umbod_version}");

    // Trigger a rebuild when the HEAD pointer or checked-out ref changes.
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/");
    println!("cargo:rerun-if-changed=.cargo_vcs_info.json");
}

/// Classify how this build was produced: `registry`, `local` or `unknown`.
///
/// Order matters.  Cargo writes `.cargo_vcs_info.json` into every packaged
/// crate, including the verification build `cargo publish` runs, and that
/// build sits inside the repository's own git tree, so git must not be
/// asked first.  The file present in `CARGO_MANIFEST_DIR` means `registry`;
/// otherwise a git work tree containing the manifest directory means
/// `local`; anything else (including every failure) means `unknown`.
fn install_source() -> &'static str {
    let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") else {
        return "unknown";
    };
    let dir = Path::new(&manifest_dir);
    if dir.join(".cargo_vcs_info.json").is_file() {
        return "registry";
    }
    let inside = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "true")
        .unwrap_or(false);
    if inside { "local" } else { "unknown" }
}

/// Return the 7-char short HEAD SHA, or `None` if git is unavailable.
fn git_short_sha() -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()?;
    if output.status.success() {
        let s = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if s.is_empty() { None } else { Some(s) }
    } else {
        None
    }
}

/// Return `"true"` when the working tree has uncommitted changes,
/// `"false"` when clean, or `None` if git is unavailable.
fn git_dirty() -> Option<String> {
    let output = Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .ok()?;
    if output.status.success() {
        let dirty = !output.stdout.is_empty();
        Some(dirty.to_string())
    } else {
        None
    }
}

/// Return an ISO-8601 UTC timestamp for the current build using the
/// `date` command.  Falls back to `"unknown"` if `date` is unavailable.
fn build_timestamp() -> String {
    // Prefer SOURCE_DATE_EPOCH for reproducible builds (same contract as
    // vergen's own timestamp logic).
    if let Ok(epoch) = std::env::var("SOURCE_DATE_EPOCH") {
        if let Ok(secs) = epoch.trim().parse::<i64>() {
            // Format as ISO-8601 UTC without pulling in a time crate dep.
            // Use `date` for portability.
            let output = Command::new("date")
                .args(["-r", &secs.to_string(), "-u", "+%Y-%m-%dT%H:%M:%SZ"])
                .output();
            if let Ok(o) = output {
                if o.status.success() {
                    let s = String::from_utf8_lossy(&o.stdout).trim().to_owned();
                    if !s.is_empty() {
                        return s;
                    }
                }
            }
        }
    }

    // Fall back to current wall-clock time.
    let output = Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output();
    match output {
        Ok(o) if o.status.success() => {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_owned();
            if s.is_empty() { "unknown".to_owned() } else { s }
        }
        _ => "unknown".to_owned(),
    }
}
